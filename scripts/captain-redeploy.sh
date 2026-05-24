#!/usr/bin/env bash
# captain-redeploy — operator-mediated daemon + runners swap.
#
# Runs the full post-merge redeploy ceremony documented in
# docs/captain-doctrine.md, end-to-end:
#   1. Pre-flight (no in-flight non-zombie briefs, no role containers).
#   2. Backup running orchestratord image to /tmp.
#   3. Fetch + ff-only pull on develop (auto-stashes uncommitted edits
#      on the touched files and pops them back after the pull).
#   4. cargo build --release for orchestrator + orchestratord + captain.
#   5. SIGTERM the running daemon (5s graceful), SIGKILL fallback.
#   6. Relaunch with the captured GITEA_TOKEN + redis pw + signing
#      key path. nohup detached.
#   7. Wait for "signing key loaded" log marker (timeout 10s).
#   8. `captain redeploy --target runners` — builds + installs EVERY
#      role-runner binary the containers bind-mount (cargo install
#      --bins; cargo is the source of truth for the runner set) and
#      verifies each installed runner's embedded SHA matches HEAD.
#      Replaces the old 2-of-14 hand-maintained install list (#713).
#
# Exits non-zero on any step failure. Prints the new daemon PID and
# the backup binary path at the end so the operator can roll back via
# `cp $BACKUP /var/mnt/workspaces/agentry/target/release/orchestratord`
# if the new daemon misbehaves.
#
# Usage: scripts/captain-redeploy.sh [--no-build] [--no-runners] [--force]
#   --no-build    skip cargo build (binaries already current)
#   --no-runners  skip cargo install for the runner binaries
#   --force       skip the in-flight brief pre-flight check (DANGEROUS
#                 — running briefs lose their daemon and orphan)

set -euo pipefail

NO_BUILD=false
NO_RUNNERS=false
FORCE=false
while [[ $# -gt 0 ]]; do
    case "$1" in
        --no-build) NO_BUILD=true; shift ;;
        --no-runners) NO_RUNNERS=true; shift ;;
        --force) FORCE=true; shift ;;
        *) echo "unknown arg: $1" >&2; exit 64 ;;
    esac
done

WORKSPACE="${AGENTRY_WORKSPACE:-/var/mnt/workspaces/agentry}"
LOCAL_BIN="${HOME}/.local/bin"
LOG_FILE="/tmp/agentry-orchestratord.log"
REDIS_PASS_FILE="${HOME}/.config/agentry/redis.password"
SIGNING_KEY="${HOME}/.config/agentry/signing.key"
REDIS_PORT=6380

for f in "$REDIS_PASS_FILE" "$SIGNING_KEY"; do
    test -f "$f" || { echo "missing required file: $f" >&2; exit 1; }
done
test -d "$WORKSPACE" || { echo "missing workspace: $WORKSPACE" >&2; exit 1; }

# Host redeploy build must NOT depend on the cross-team sccache-redis the host
# cargo config points at (redis://127.0.0.1:6382). Agentry's canonical sccache
# (agentry-sccache-redis) is container-network-scoped per justfile agentry-net-up
# and is not host-reachable, so the redeploy bypasses sccache to stay resilient
# regardless of host backend health. Empty RUSTC_WRAPPER disables the wrapper
# for this script's cargo build and the child captain redeploy cargo install
# (env inherited).
export RUSTC_WRAPPER=

PW=$(cat "$REDIS_PASS_FILE")
OLDPID=$(pgrep -x orchestratord || true)
[ -n "$OLDPID" ] || { echo "no orchestratord process found; nothing to swap" >&2; exit 1; }
echo "==> running daemon: pid=$OLDPID"

echo "==> pre-flight: in-flight briefs"
INFLIGHT_COUNT=0
while IFS= read -r key; do
    [ -n "$key" ] || continue
    state=$(redis-cli -p "$REDIS_PORT" -a "$PW" --no-auth-warning GET "$key" 2>/dev/null || true)
    [ -n "$state" ] || continue
    kind=$(printf '%s' "$state" | python3 -c 'import sys,json; print(json.loads(sys.stdin.read())["state"].get("kind",""))' 2>/dev/null || true)
    case "$kind" in
        ""|shipped|failed) ;;
        *) echo "  in-flight: $key => $kind"; INFLIGHT_COUNT=$((INFLIGHT_COUNT+1)) ;;
    esac
done < <(redis-cli -p "$REDIS_PORT" -a "$PW" --no-auth-warning KEYS 'agentry:brief:*:state' 2>/dev/null)
if [ "$INFLIGHT_COUNT" -gt 0 ] && [ "$FORCE" != true ]; then
    echo "==> abort: $INFLIGHT_COUNT non-terminal briefs in-flight. Wait for them or pass --force." >&2
    echo "   (zombie states from pre-fix daemons are also flagged; use --force after a visual review.)" >&2
    exit 2
fi

echo "==> pre-flight: role containers"
ROLE_CONTAINERS=$(podman ps --format '{{.Names}}' 2>/dev/null | grep '^agentry-agt_' || true)
if [ -n "$ROLE_CONTAINERS" ] && [ "$FORCE" != true ]; then
    echo "==> abort: role containers running" >&2
    echo "$ROLE_CONTAINERS" | sed 's/^/   /' >&2
    exit 2
fi

echo "==> capture GITEA_TOKEN from running daemon env"
TOKEN=$(tr '\0' '\n' < "/proc/$OLDPID/environ" | grep '^GITEA_TOKEN=' | cut -d= -f2- || true)
if [ -z "$TOKEN" ]; then
    TOKEN="${GITEA_TOKEN:-}"
fi
if [ -z "$TOKEN" ]; then
    _KEYS_ENV="${HOME}/.config/agentry/api-keys.env"
    # shellcheck source=/dev/null
    [ -f "$_KEYS_ENV" ] && source "$_KEYS_ENV"
    TOKEN="${GITEA_TOKEN:-}"
fi
[ -n "$TOKEN" ] || {
    echo "GITEA_TOKEN not found in any of:" >&2
    echo "  1. /proc/$OLDPID/environ (running daemon env)" >&2
    echo "  2. shell environment (GITEA_TOKEN not set)" >&2
    echo "  3. ${HOME}/.config/agentry/api-keys.env (file missing or token absent)" >&2
    echo "Set GITEA_TOKEN before relaunch." >&2
    exit 1
}

echo "==> backup running daemon image to /tmp"
BACKUP="/tmp/orchestratord.backup-$(date -u +%Y%m%dT%H%M%SZ)-pid$OLDPID"
cp "/proc/$OLDPID/exe" "$BACKUP"
echo "   $BACKUP"

echo "==> fetch + ff-only pull on develop"
cd "$WORKSPACE"
git fetch --quiet origin develop
# stash uncommitted edits on the dirty files so the pull can ff. Pop after.
DIRTY_FILES=$(git diff --name-only HEAD 2>/dev/null || true)
STASHED=false
if [ -n "$DIRTY_FILES" ]; then
    echo "==> stashing uncommitted edits:"
    printf '%s\n' "$DIRTY_FILES" | sed 's/^/   /'
    git stash push -m "captain-redeploy-tmp" -- $DIRTY_FILES >/dev/null
    STASHED=true
fi
git pull --ff-only --quiet origin develop
if [ "$STASHED" = true ]; then
    git stash pop --quiet
fi
echo "==> develop tip: $(git log --oneline -1 HEAD)"

if [ "$NO_BUILD" != true ]; then
    echo "==> cargo build --release (daemon + orchestrator-cli + captain-cli)"
    # Runner binaries are built + installed in step 8 via
    # `captain redeploy --target runners` (cargo install --bins), which is the
    # single source of truth for the runner set. `captain` IS built here
    # because step 8 invokes it.
    cargo build --release \
        --bin orchestrator --bin orchestratord --bin captain
fi

echo "==> SIGTERM daemon $OLDPID (5s graceful)"
kill -TERM "$OLDPID"
for _ in 1 2 3 4 5; do
    kill -0 "$OLDPID" 2>/dev/null || break
    sleep 1
done
if kill -0 "$OLDPID" 2>/dev/null; then
    echo "==> daemon did not exit; SIGKILL"
    kill -9 "$OLDPID"
    sleep 1
fi

echo "==> relaunch daemon"
# Source api-keys.env so XAI_API_KEY / GEMINI_API_KEY /
# GEMINI_MODEL propagate to the new daemon and through to
# spawned containers (closes #684 — without this, the watchdog
# boots dormant and ac-verifier-gemini downgrades to compile-
# time default model after every captain-redeploy).
if [ -f "${HOME}/.config/agentry/api-keys.env" ]; then
    set -a
    # shellcheck disable=SC1091
    . "${HOME}/.config/agentry/api-keys.env"
    set +a
fi
# Guard: Claude-backed roles require CLAUDE_CODE_OAUTH_TOKEN in the daemon env.
# If it is absent the relaunched daemon will boot fine but every Claude role
# (coder/reviewer/ac-verifier-claude/archaeologist/planner) will fail with
# "Not logged in". Mirror the XAI_API_KEY dormant-warning style — warn loudly
# but do not abort (some deployments run no Claude roles).
if [ -z "${CLAUDE_CODE_OAUTH_TOKEN:-}" ]; then
    echo "" >&2
    echo "==> WARNING: CLAUDE_CODE_OAUTH_TOKEN is unset or empty." >&2
    echo "    Claude-backed roles (coder/reviewer/ac-verifier-claude/" >&2
    echo "    archaeologist/planner) will fail with 'Not logged in'." >&2
    echo "    CLAUDE_CODE_OAUTH_TOKEN must be present in:" >&2
    echo "    ~/.config/agentry/api-keys.env" >&2
    echo "" >&2
fi
nohup env \
    AGENTRY_REDIS__URL="redis://:${PW}@127.0.0.1:${REDIS_PORT}" \
    AGENTRY_REDIS_PASSWORD="$PW" \
    AGENTRY_SIGNING__KEY_PATH="$SIGNING_KEY" \
    GITEA_TOKEN="$TOKEN" \
    XAI_API_KEY="${XAI_API_KEY:-}" \
    GEMINI_API_KEY="${GEMINI_API_KEY:-}" \
    GEMINI_MODEL="${GEMINI_MODEL:-gemini-2.5-flash-lite}" \
    PATH="$PATH" \
    HOME="$HOME" \
    "$WORKSPACE/target/release/orchestratord" \
    > "$LOG_FILE" 2>&1 &
disown
unset TOKEN

echo "==> wait for boot marker"
for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 1
    if grep -q 'signing key loaded' "$LOG_FILE" 2>/dev/null; then
        break
    fi
done
if ! grep -q 'signing key loaded' "$LOG_FILE" 2>/dev/null; then
    echo "==> BOOT FAILED — daemon did not log 'signing key loaded' within 10s" >&2
    tail -20 "$LOG_FILE" >&2
    echo "==> rollback: cp $BACKUP $WORKSPACE/target/release/orchestratord && rerun" >&2
    exit 3
fi
NEWPID=$(pgrep -x orchestratord)
echo "==> daemon swapped: $OLDPID → $NEWPID"

echo "==> seed registry (roles + topologies)"
# The role/topology catalog persists in Redis and is NOT re-seeded on daemon
# restart. A brief adding a seed/roles/*.json (e.g. #822 ac-verifier-mistral-
# agentry) is invisible until 'orchestrator seed' runs. Idempotent: first-
# writer-wins skips existing entries.
AGENTRY_REDIS__URL="redis://:${PW}@127.0.0.1:${REDIS_PORT}" "$WORKSPACE/target/release/orchestrator" seed

if [ "$NO_RUNNERS" != true ]; then
    echo "==> deploy ALL role-runner binaries into ~/.local/bin (+ SHA verify)"
    # Delegates to `captain redeploy --target runners`, which runs
    # `cargo install --path crates/agentry-role-runtime --bins` (cargo
    # enumerates every [[bin]] — the drift-proof source of truth) and then
    # verifies every installed `*-runner` carries the workspace HEAD SHA.
    # This replaces the old hand-maintained two-binary list that left 12 of
    # 14 runners stale and triggered ContainerSHAStaleness spawn refusals
    # (#713). A stale/partial install now fails loudly HERE, not mid-brief.
    "$WORKSPACE/target/release/captain" redeploy --target runners
fi

echo "==> done. backup=$BACKUP newpid=$NEWPID"
