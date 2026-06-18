# agentry — dev workflow

# Environment — LOCAL podman Redis. NEVER prod.
# Password lives at ~/.config/agentry/redis.password (600, gitignored).
# Port 6380 to avoid collisions with any other local Redis.
#
# Config is loaded via figment (see config.rs). Load order:
#   1. defaults in code
#   2. ~/.config/agentry/agentry.toml (optional; see agentry.example.toml)
#   3. env vars prefixed AGENTRY_ with nested keys split by __
#
# Env-var names use the figment __ nesting:
#   AGENTRY_REDIS__URL           (maps to redis.url)
#   AGENTRY_DASHBOARD__PORT      (maps to dashboard.port)
#   AGENTRY_SIGNING__KEY_PATH    (maps to signing.key_path)
export AGENTRY_REDIS_PASSWORD := `cat ~/.config/agentry/redis.password 2>/dev/null || echo ""`
export AGENTRY_REDIS__URL := "redis://:" + AGENTRY_REDIS_PASSWORD + "@127.0.0.1:6380"
export AGENTRY_MEILI__URL := env_var_or_default("AGENTRY_MEILI__URL", "http://127.0.0.1:7700")
# Canonical cheap-model env contract — ac-verifier-openai-compat inherits these
# via passthru_env in the role JSON. The actual values are provided at runtime
# by the operator's env (e.g. ~/.config/agentry/api-keys.env); the fallbacks
# here default to the xAI/Grok endpoint and model for local dev and CI.
# Override all three to switch to a different OpenAI-compatible provider.
export CHEAP_MODEL_URL := env_var_or_default("CHEAP_MODEL_URL", "https://api.x.ai/v1/chat/completions")
export CHEAP_MODEL := env_var_or_default("CHEAP_MODEL", "grok-4-fast")
export AGENTRY_DASHBOARD__PORT := "7800"
export RUST_LOG := env_var_or_default("RUST_LOG", "orchestrator=info,info")

# Default
default:
    @just --list

# Build ra-query into ~/.local/bin/ra-query for the reviewer bind-mount.
# Operator-invoked; idempotent. reviewer-claude / reviewer-mechanical bind-mount
# this host path to /usr/local/bin/ra-query, so the binary MUST link against the
# REVIEWER CONTAINER's glibc, not the host's. A host `cargo install` links host
# glibc (e.g. Fedora 44 glibc 2.43) and then fails inside the older-glibc reviewer
# image with `GLIBC_2.43 not found`, which fail-closes reviewer-claude's ra-query
# complexity fence on EVERY code brief (incident 2026-06-02). So this recipe builds
# INSIDE the reviewer image — read from the role JSON so the build target and the
# runtime can never skew — and a post-build smoke-check INSIDE that image is a HARD
# fence: a binary that cannot link there is never installed. An older-glibc build is
# forward-compatible, so the same binary also runs on the host. http.sslVerify is
# disabled only inside the ephemeral build container for the lab gitea fetch (the
# oauth2 token authenticates; the host trusts the lab cert, a fresh container does not).
ra-query-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    : ${GITEA_TOKEN:?GITEA_TOKEN must be set}
    RA_QUERY_REV=$(cat .cfdb/ra-query.rev | tr -d '[:space:]')
    IMG=$(jq -r '.image' seed/roles/reviewer-claude-agentry-v1.json)
    OUT=$(mktemp -d)
    trap 'rm -rf "$OUT"' EXIT
    podman run --rm --network=host \
        -e GITEA_TOKEN="$GITEA_TOKEN" \
        -e RA_QUERY_REV="$RA_QUERY_REV" \
        -e CARGO_NET_GIT_FETCH_WITH_CLI=true \
        -v "$OUT":/out:z \
        "$IMG" \
        bash -c 'set -euo pipefail
            git config --global http.sslVerify false
            cargo install --git https://oauth2:${GITEA_TOKEN}@agency.lab:3000/yg/ra-query.git \
                --rev "${RA_QUERY_REV}" --root /tmp/raq --locked ra-query
            cp /tmp/raq/bin/ra-query /out/ra-query'
    mkdir -p ~/.local/bin
    install -m 0755 "$OUT/ra-query" ~/.local/bin/ra-query
    # HARD FENCE: the installed binary MUST link inside the reviewer image, else
    # the build above is the bug — never ship a binary the bind-mount container
    # cannot run. `set -e` aborts the recipe on a non-zero smoke-check.
    podman run --rm -v "$HOME/.local/bin/ra-query":/usr/local/bin/ra-query:ro,z "$IMG" ra-query --version
    echo "ra-query installed at ~/.local/bin/ra-query (rev=$RA_QUERY_REV, built+verified in $IMG)"

# Build/install rtk into ~/.local/bin/rtk — CLI-output compression layer
# that reduces LLM token consumption on bash tool-call outputs (60-90%
# on common dev commands per upstream). Operator-invoked; idempotent.
# Subsequent phases of #138 add the bind-mount on the agent containers.
rtk-binary:
    cargo install --git https://github.com/rtk-ai/rtk --locked --root ~/.local

# Build dead-pub-check into ~/.local/bin/dead-pub-check for the coder-claude
# bind-mount. Operator-invoked; idempotent. Coder-claude container expects the
# binary at this path (matches the existing ~/.local/bin/ra-query pattern).
dead-pub-check-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/coder-precommit --bin dead-pub-check --root ~/.local --locked --quiet
    test -x ~/.local/bin/dead-pub-check
    echo "dead-pub-check installed at ~/.local/bin/dead-pub-check"

# Build ac-verifier into ~/.local/bin/ac-verifier for the
# ac-verifier-claude-agentry bind-mount. Operator-invoked; idempotent.
ac-verifier-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/coder-precommit --bin ac-verifier --root ~/.local --locked --quiet
    test -x ~/.local/bin/ac-verifier
    echo "ac-verifier installed at ~/.local/bin/ac-verifier"

# Build ac-verifier-gemini into ~/.local/bin/ac-verifier-gemini for the
# ac-verifier-gemini-agentry bind-mount. Operator-invoked; idempotent.
ac-verifier-gemini-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/coder-precommit --bin ac-verifier-gemini --root ~/.local --locked --quiet
    test -x ~/.local/bin/ac-verifier-gemini
    echo "ac-verifier-gemini installed at ~/.local/bin/ac-verifier-gemini"

# Build ac-verifier-openai-compat into ~/.local/bin/ac-verifier-openai-compat
# for BOTH the ac-verifier-grok-agentry and ac-verifier-mistral-agentry
# bind-mounts: #2024 collapsed the per-vendor GrokProvider/MistralProvider into
# one OpenAiCompatProvider + one binary, so both roles run the same binary and
# differ only by the injected CHEAP_MODEL_* env. Operator-invoked; idempotent.
# (Replaces the former ac-verifier-grok-binary / ac-verifier-mistral-binary
# recipes, which built bins #2024 deleted — #2037.)
ac-verifier-openai-compat-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/coder-precommit --bin ac-verifier-openai-compat --root ~/.local --locked --quiet
    test -x ~/.local/bin/ac-verifier-openai-compat
    echo "ac-verifier-openai-compat installed at ~/.local/bin/ac-verifier-openai-compat"

# Build ship into ~/.local/bin/ship for the coder-claude-agentry bind-mount.
# Operator-invoked; idempotent. EPIC #152 brief 1 — stub binary.
ship-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/coder-precommit --bin ship --root ~/.local --locked --quiet
    test -x ~/.local/bin/ship
    echo "ship installed at ~/.local/bin/ship"

# Build null-agent into ~/.local/bin/null-agent — first role binary under
# EPIC #161 (bash → Rust port). Used by the null-agent-agentry role in
# agentry-null-v0 topology. Operator-invoked; idempotent.
null-agent-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin null-agent --root ~/.local --locked --quiet
    test -x ~/.local/bin/null-agent
    echo "null-agent installed at ~/.local/bin/null-agent"

# === DEV-ITERATION RUNNER RECIPES ===
#
# The recipes below build + install one runner binary at a time. They exist
# for DEV ITERATION ONLY — rapid recompile of a single runner while debugging
# a brief, or first-time bring-up of a brand-new runner crate.
#
# DO NOT use them as a redeploy step. They install one runner without
# rebuilding the daemon or verifying the fleet's SHA uniformity, producing
# exactly the daemon-vs-runner SHA mismatch the runtime fence
# (`spawner.rs::check_container_sha_freshness`) refuses on with
# `Reason::ContainerSHAStaleness`. The only sanctioned redeploy path is
# `just redeploy` (atomic rebuild + SHA fence + dev-up).
# See docs/captain-doctrine.md ## Canonical redeploy.
#
# === END DEV-ITERATION WARNING ===

# Build ac-verifier-runner into ~/.local/bin/ac-verifier-runner — the shared
# workspace-prep + provider-invocation runner for ac-verifier-{claude,gemini,
# grok}-agentry roles. EPIC #161 Wave 1.3. Operator-invoked; idempotent. The
# three roles bind-mount this binary at /usr/local/bin/ac-verifier-runner and
# pass --provider {claude,gemini,grok} on the entrypoint exec line.
ac-verifier-runner-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin ac-verifier-runner --root ~/.local --locked --quiet
    test -x ~/.local/bin/ac-verifier-runner
    echo "ac-verifier-runner installed at ~/.local/bin/ac-verifier-runner"

# Build reviewer-claude-runner into ~/.local/bin/reviewer-claude-runner — the
# workspace-prep + claude-streaming + finding-emission runner for the
# reviewer-claude-agentry role. EPIC #161 Wave 1.4. Operator-invoked;
# idempotent. The role bind-mounts this binary at
# /usr/local/bin/reviewer-claude-runner and execs it directly.
reviewer-claude-runner-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin reviewer-claude-runner --root ~/.local --locked --quiet
    test -x ~/.local/bin/reviewer-claude-runner
    echo "reviewer-claude-runner installed at ~/.local/bin/reviewer-claude-runner"

# Build coder-claude-runner into ~/.local/bin/coder-claude-runner — the
# entrypoint half of the coder-claude-agentry role (Wave 1.2a). Reads the
# bundle, builds the verb-structured prompt with optional rework banner,
# writes /tmp/brief_vars.sh for the (still-bash) exitpoint, and streams
# claude. Operator-invoked; idempotent. The role bind-mounts this binary
# at /usr/local/bin/coder-claude-runner. Wave 1.2b will port the exitpoint.
coder-claude-runner-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin coder-claude-runner --root ~/.local --locked --quiet
    test -x ~/.local/bin/coder-claude-runner
    echo "coder-claude-runner installed at ~/.local/bin/coder-claude-runner"

# Build post-mortem-clusterer-runner into ~/.local/bin/... — the dummy
# diagnostic crew member that writes a hardcoded Lesson markdown.
# Operator-invoked; idempotent. The role bind-mounts this binary at
# /usr/local/bin/post-mortem-clusterer-runner.
post-mortem-clusterer-runner-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin post-mortem-clusterer-runner --root ~/.local --locked --quiet
    test -x ~/.local/bin/post-mortem-clusterer-runner
    echo "post-mortem-clusterer-runner installed at ~/.local/bin/post-mortem-clusterer-runner"

# Build intent-indexer-runner into ~/.local/bin/intent-indexer-runner — the
# write-side memory indexer runner for the intent-indexer-agentry role (#919 M2).
# Operator-invoked; idempotent. The role bind-mounts this binary at
# /usr/local/bin/intent-indexer-runner.
intent-indexer-runner-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin intent-indexer-runner --root ~/.local --locked --quiet
    test -x ~/.local/bin/intent-indexer-runner
    echo "intent-indexer-runner installed at ~/.local/bin/intent-indexer-runner"

# Build auditor-claude-runner into ~/.local/bin/auditor-claude-runner — the
# full lifecycle runner for the auditor-claude-agentry role (EPIC #161
# Wave 2 port of AUDITOR_CLAUDE_AGENTRY_SCRIPT). Operator-invoked;
# idempotent. The role bind-mounts this binary at
# /usr/local/bin/auditor-claude-runner.
auditor-claude-runner-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin auditor-claude-runner --root ~/.local --locked --quiet
    test -x ~/.local/bin/auditor-claude-runner
    echo "auditor-claude-runner installed at ~/.local/bin/auditor-claude-runner"

# Build archaeologist-runner into ~/.local/bin/archaeologist-runner — the
# full lifecycle runner for the archaeologist-claude-agentry role (EPIC #161
# Wave 3 port of ARCHAEOLOGIST_CLAUDE_AGENTRY_SCRIPT). Operator-invoked;
# idempotent. The role bind-mounts this binary at
# /usr/local/bin/archaeologist-runner.
archaeologist-runner-binary:
    cargo install --path crates/agentry-role-runtime --bin archaeologist-runner --root ~/.local --locked

# Build ci-watcher-runner into ~/.local/bin/ci-watcher-runner — the full
# lifecycle runner for the ci-watcher-agentry role (EPIC #161 Wave 2 port
# of CI_WATCHER_AGENTRY_SCRIPT). Operator-invoked; idempotent. The role
# bind-mounts this binary at /usr/local/bin/ci-watcher-runner.
ci-watcher-runner-binary:
    cargo install --path crates/agentry-role-runtime --bin ci-watcher-runner --root ~/.local --locked

# Build shipper-runner into ~/.local/bin/shipper-runner — the full lifecycle
# runner for the shipper-agentry role (EPIC #161 wave-bash port of
# SHIPPER_AGENTRY_SCRIPT). v2 keeps the GITEA_TOKEN out of every URL —
# auth flows only via `-c http.extraheader` (git) and the `Authorization:`
# header (curl). Operator-invoked; idempotent. The role bind-mounts this
# binary at /usr/local/bin/shipper-runner.
shipper-runner-binary:
    cargo install --path crates/agentry-role-runtime --bin shipper-runner --root ~/.local --locked

# Build verifier-dol-runner into ~/.local/bin/verifier-dol-runner — the
# full lifecycle runner for the verifier-claude-agentry role (EPIC #161
# Wave 3 port of VERIFIER_CLAUDE_AGENTRY_SCRIPT — the DOL verifier that
# runs the brief's success_criteria and maps exit code to verdict).
# Operator-invoked; idempotent. The role bind-mounts this binary at
# /usr/local/bin/verifier-dol-runner.
verifier-dol-runner-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin verifier-dol-runner --root ~/.local --locked --quiet
    test -x ~/.local/bin/verifier-dol-runner
    echo "verifier-dol-runner installed at ~/.local/bin/verifier-dol-runner"

# Build planner-runner into ~/.local/bin/planner-runner — the full lifecycle
# runner for the planner-claude-agentry role (EPIC #161 Wave 3 port of
# PLANNER_CLAUDE_AGENTRY_SCRIPT). Operator-invoked; idempotent. The role
# bind-mounts this binary at /usr/local/bin/planner-runner.
planner-runner-binary:
    cargo install --path crates/agentry-role-runtime --bin planner-runner --root ~/.local --locked

# Build pr-rebaser-runner into ~/.local/bin/pr-rebaser-runner — the full
# lifecycle runner for the pr-rebaser-agentry role (EPIC #161 port of
# PR_REBASER_AGENTRY_SCRIPT). Operator-invoked; idempotent.
pr-rebaser-runner-binary:
    cargo install --path crates/agentry-role-runtime --bin pr-rebaser-runner --root ~/.local --locked

# Build preflight-criterion-runner into ~/.local/bin/preflight-criterion-runner
# — the full lifecycle runner for the preflight-criterion-agentry role
# (EPIC #161 wave-bash port of PREFLIGHT_CRITERION_AGENTRY_SCRIPT — issue #84
# baseline analyser that runs the brief's success_criteria and emits Warn
# findings for canonical broken patterns). Operator-invoked; idempotent. The
# role bind-mounts this binary at /usr/local/bin/preflight-criterion-runner.
preflight-criterion-runner-binary:
    cargo install --path crates/agentry-role-runtime --bin preflight-criterion-runner --root ~/.local --locked

# Build reviewer-mechanical-runner into ~/.local/bin/reviewer-mechanical-runner — the
# full lifecycle runner for the reviewer-mechanical-agentry role (EPIC #161
# Wave 2 final slice). The role bind-mounts this binary at
# /usr/local/bin/reviewer-mechanical-runner.
reviewer-mechanical-runner-binary:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install --path crates/agentry-role-runtime --bin reviewer-mechanical-runner --root ~/.local --locked --quiet
    test -x ~/.local/bin/reviewer-mechanical-runner

# Build quality-fast into ~/.local/bin/quality-fast for the coder-claude
# bind-mount. Operator-invoked; idempotent. Composes external CLI invocations
# against pre-paid indices for fast no-compile feedback to the coder.
quality-fast:
    cargo build --release -p quality-fast
    cp target/release/quality-fast ~/.local/bin/quality-fast

# Build everything
build:
    cargo build --workspace --release

# Run tests
test:
    cargo test --workspace --tests

# Format + lint
check:
    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings

# Fix lint
fix:
    cargo fmt
    cargo clippy --workspace --fix --allow-dirty --allow-staged

# Start local dev Redis container on :6380. Idempotent.
dev-redis-up:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p ~/.config/agentry
    if [ ! -f ~/.config/agentry/redis.password ]; then
        openssl rand -base64 24 | tr -d '\n/+=' > ~/.config/agentry/redis.password
        chmod 600 ~/.config/agentry/redis.password
        echo "generated a new dev redis password"
    fi
    PW=$(cat ~/.config/agentry/redis.password)
    if podman container exists agentry-dev-redis; then
        echo "agentry-dev-redis already exists; (re)starting..."
        podman start agentry-dev-redis > /dev/null
    else
        if ! podman network exists agentry-net; then
            podman network create agentry-net > /dev/null
        fi
        podman volume inspect agentry-dev-redis-data >/dev/null 2>&1 || podman volume create agentry-dev-redis-data > /dev/null
        podman run -d \
            --name agentry-dev-redis \
            --network agentry-net \
            -p 127.0.0.1:6380:6379 \
            -v agentry-dev-redis-data:/data \
            docker.io/library/redis:7-alpine \
            redis-server --requirepass "$PW" --appendonly yes --maxmemory 4gb --maxmemory-policy noeviction > /dev/null
        echo "created agentry-dev-redis"
    fi
    sleep 1
    redis-cli -h 127.0.0.1 -p 6380 -a "$PW" --no-auth-warning ping

dev-redis-down:
    -podman stop agentry-dev-redis
    -podman rm agentry-dev-redis

# Start local Meilisearch container on 127.0.0.1:7700. Idempotent.
meilisearch-up:
    #!/usr/bin/env bash
    set -euo pipefail
    # A container that `Exited` on reboot still *exists*, so gating on
    # existence alone (and exiting 0) silently leaves a stopped container
    # stopped — then the `dev-up` running-state guard aborts the whole
    # redeploy after the full build (#1417). Mirror `dev-redis-up`: if the
    # container exists, (re)start it (a no-op when already running);
    # otherwise create it. Ensure the network exists on BOTH paths so a
    # manually-removed `agentry-net` doesn't break the restart path.
    if ! podman network exists agentry-net; then
        podman network create agentry-net > /dev/null
    fi
    if podman container exists agentry-meilisearch; then
        echo "agentry-meilisearch already exists; (re)starting..."
        if ! podman start agentry-meilisearch > /dev/null; then
            echo "ERROR: podman start agentry-meilisearch failed; inspect with \`podman ps -a\` / \`podman logs agentry-meilisearch\`, or reset via \`just meilisearch-down && just meilisearch-up\`." >&2
            exit 1
        fi
    else
        podman run -d \
            --name agentry-meilisearch \
            --network agentry-net \
            -p 127.0.0.1:7700:7700 \
            getmeili/meilisearch:v1.10 > /dev/null
        echo "created agentry-meilisearch"
    fi
    # Fence: do NOT return success until Meilisearch actually answers
    # /health. `podman start` returns BEFORE the process is serving, so an
    # instant `status=running` probe races the start transition and can
    # false-fail on a loaded host (exactly the post-reboot path this fixes).
    # Health-available is the stronger assertion `dev-up`'s `status=running`
    # guard needs and absorbs that window via the retry loop — so a stopped
    # container can never again be reported "already running" (#1417).
    for _ in {1..30}; do
        if curl -fsS http://127.0.0.1:7700/health 2>/dev/null | grep -q '"status":"available"'; then
            echo "agentry-meilisearch up (health: available)"
            exit 0
        fi
        sleep 1
    done
    echo "ERROR: agentry-meilisearch did not become healthy within 30s; check \`podman ps -a\` and \`podman logs agentry-meilisearch\`." >&2
    exit 1

meilisearch-down:
    -podman stop agentry-meilisearch
    -podman rm agentry-meilisearch

# Create the podman network every agentry-spawned container joins, and bring
# up a dedicated `agentry-sccache-redis` container attached to it so roles
# with `sccache=true` can reach the compile cache by DNS name. Orchestratord
# itself runs on the host and reaches agentry-dev-redis via the existing
# 127.0.0.1:6380 port mapping — it doesn't need agentry-net. Idempotent.
agentry-net-up:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! podman network exists agentry-net; then
        podman network create agentry-net > /dev/null
        echo "created podman network agentry-net"
    else
        echo "agentry-net already exists"
    fi
    # agentry-scoped sccache backend. Kept separate from any other `sccache-redis`
    # container so we don't touch cross-team state. No host port mapping — only
    # reachable from containers on agentry-net.
    # maxmemory must hold the workspace's hot compile-artifact set (debug +
    # release profiles + deps; local target/ is ~9G). At 2gb the LRU thrashed —
    # verifier-tier compile time 3.5x'd the day the cache hit its ceiling
    # (2026-06-10: reviewer-mechanical median 265s → 929s, 2870 keys evicted).
    if podman container exists agentry-sccache-redis; then
        podman start agentry-sccache-redis > /dev/null 2>&1 || true
        echo "agentry-sccache-redis already exists; (re)started"
    else
        podman volume inspect agentry-sccache-data >/dev/null 2>&1 || podman volume create agentry-sccache-data > /dev/null
        podman run -d \
            --name agentry-sccache-redis \
            --network agentry-net \
            -v agentry-sccache-data:/data \
            docker.io/library/redis:7-alpine \
            redis-server --maxmemory 8gb --maxmemory-policy allkeys-lru --appendonly no > /dev/null
        echo "created agentry-sccache-redis on agentry-net"
    fi
    sleep 1
    # Smoke test: reach the cache by DNS name from an ephemeral container on agentry-net.
    podman run --rm --network agentry-net docker.io/library/redis:7-alpine \
        redis-cli -h agentry-sccache-redis -p 6379 ping

agentry-net-down:
    -podman stop agentry-sccache-redis
    -podman rm agentry-sccache-redis
    -podman network rm -f agentry-net

# Start the dedicated ephemeral test redis on :6381 (agentry-net, no password, no persistence).
# Kept separate from state redis (6380) and sccache redis (6382) per CLAUDE.md three-instance rule.
# reviewer-mechanical and any role with container_redis_url="redis://agentry-test-redis:6379"
# run their real-infra tests against this instance — never the state redis.
test-redis-up:
    #!/usr/bin/env bash
    set -euo pipefail
    if ! podman network exists agentry-net; then
        podman network create agentry-net > /dev/null
    fi
    if podman container exists agentry-test-redis; then
        echo "agentry-test-redis already exists; (re)starting..."
        podman start agentry-test-redis > /dev/null
    else
        podman run -d \
            --name agentry-test-redis \
            --network agentry-net \
            -p 127.0.0.1:6381:6379 \
            docker.io/library/redis:7-alpine \
            redis-server --save "" --appendonly no > /dev/null
        echo "created agentry-test-redis on agentry-net (host:6381, no password, no persistence)"
    fi
    sleep 1
    # Smoke test: reach by DNS name from an ephemeral container on agentry-net.
    podman run --rm --network agentry-net docker.io/library/redis:7-alpine \
        redis-cli -h agentry-test-redis -p 6379 ping

test-redis-down:
    -podman stop agentry-test-redis
    -podman rm agentry-test-redis

# Start dev infra (orchestratord + dashboard as user processes, podman for agents)
dev-up: dev-redis-up meilisearch-up test-redis-up build
    #!/usr/bin/env bash
    set -euo pipefail
    # Deploy mutex (#1844): serialize against concurrent dev-down/redeploy
    # unless the caller (redeploy) already holds the lock and re-enters via
    # the env marker. The double-boot defect lives exactly here — two dev-up
    # bodies racing to spawn orchestratord and last-writer-win the pidfile.
    if [ "${AGENTRY_DEPLOY_LOCK_HELD:-0}" != "1" ]; then
        LOCK_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/agentry"
        mkdir -p "$LOCK_DIR"
        exec 200>"$LOCK_DIR/deploy.lock"
        if ! flock -n 200; then
            echo "dev-up: another deploy operation is in progress (holder: $(cat "$LOCK_DIR/deploy.holder" 2>/dev/null || echo unknown)); aborting" >&2
            exit 1
        fi
        echo "pid=$$ recipe=dev-up at=$(date -u +%FT%TZ)" > "$LOCK_DIR/deploy.holder"
    fi
    # Source api-keys.env into the daemon's launch env BEFORE spawning
    # orchestratord/dashboard. Without this, the daemon inherits the
    # interactive shell env and every forge / model-provider token
    # (GITEA_TOKEN, CLAUDE_CODE_OAUTH_TOKEN, XAI_API_KEY, GEMINI_API_KEY,
    # MISTRAL_API_KEY, AGENTRY_DREAMING__ENABLED) is missing — the
    # FSM-merge rail goes BLIND at boot, captain_freshness fails, profile
    # fetch is skipped, and every Claude-backed role spawns "Not logged
    # in" at the container. Sourcing here is the canonical defender on
    # the `just redeploy` → `just dev-up` path.
    api_keys="${HOME}/.config/agentry/api-keys.env"
    if [ -f "$api_keys" ]; then
        set -a
        # shellcheck disable=SC1090
        source "$api_keys"
        set +a
    else
        echo "WARNING: $api_keys missing — daemon will boot WITHOUT api keys (rail blind, providers offline)" >&2
    fi
    # Pre-launch token-presence guard: per captain-doctrine.md "(b)" — a
    # daemon that boots without GITEA_TOKEN renders the FSM-merge rail
    # silently blind. Surface it loudly here at error-level. Does not
    # hard-abort because lab deployments without forge integration are
    # legitimate.
    if [ -z "${GITEA_TOKEN:-}" ]; then
        echo "ERROR: GITEA_TOKEN unset post-source — FSM-merge rail will be BLIND; daemon boots anyway" >&2
    fi
    if [ -z "${CLAUDE_CODE_OAUTH_TOKEN:-}" ]; then
        echo "ERROR: CLAUDE_CODE_OAUTH_TOKEN unset post-source — every Claude-backed role will fail 'Not logged in' at spawn; daemon boots anyway" >&2
    fi
    # Memory-substrate precondition (#919/#920): the daemon's chain_trigger
    # emits an intent-indexer brief per terminal verdict, which writes to
    # Meilisearch via AGENTRY_MEILI__URL. A missing URL or a down container
    # turns every terminal verdict into a cascading sleeptime-brief failure.
    # Hard-abort here rather than boot a daemon that will fan out failures.
    if [ -z "${AGENTRY_MEILI__URL:-}" ]; then
        echo "ERROR: AGENTRY_MEILI__URL unset post-source — memory substrate (#474) cannot reach Meilisearch; refusing to start daemon" >&2
        exit 1
    fi
    if ! podman ps -q --filter "name=^agentry-meilisearch$" --filter "status=running" | grep -q .; then
        echo "ERROR: agentry-meilisearch container is not running; run \`just meilisearch-up\` first (or check podman). Refusing to start daemon." >&2
        exit 1
    fi
    # Ensure Redis is reachable
    redis-cli -u "$AGENTRY_REDIS__URL" ping > /dev/null
    # Seed roles + teams in Redis
    ./target/release/orchestrator seed
    # Start orchestratord + dashboard (background, pids in /tmp/agentry-*.pid)
    _ORCH_LOG="${XDG_STATE_HOME:-$HOME/.local/state}/agentry/orchestratord.log"
    mkdir -p "$(dirname "$_ORCH_LOG")"
    # Rotate the prior log before starting — preserves the previous boot's
    # record instead of truncating it (#1920 fix direction 2). Keep at most 5
    # prior generations; older ones are pruned to bound disk usage.
    if [ -f "$_ORCH_LOG" ]; then
        _ORCH_LOG_TS=$(date -u +%Y%m%dT%H%M%SZ)
        mv "$_ORCH_LOG" "${_ORCH_LOG%.log}.${_ORCH_LOG_TS}.log"
        ls -1t "${_ORCH_LOG%.log}."*.log 2>/dev/null | tail -n +6 | xargs -r rm -f
    fi
    # 200>&- closes the deploy-mutex fd (#1844) for the daemons: a backgrounded
    # process inheriting the flock fd would hold the lock for its whole
    # lifetime and wedge every later redeploy.
    ./target/release/orchestratord > "$_ORCH_LOG" 2>&1 200>&- &
    echo $! > /tmp/agentry-orchestratord.pid
    ./target/release/orchestrator-dashboard > /tmp/agentry-dashboard.log 2>&1 200>&- &
    echo $! > /tmp/agentry-dashboard.pid
    sleep 1
    echo "orchestratord pid: $(cat /tmp/agentry-orchestratord.pid)"
    echo "dashboard pid:    $(cat /tmp/agentry-dashboard.pid)"
    echo "dashboard:        http://localhost:$AGENTRY_DASHBOARD__PORT"

# Stop dev infra
dev-down:
    #!/usr/bin/env bash
    # Deploy mutex (#1844): serialize against concurrent dev-up/redeploy unless
    # the caller (redeploy) already holds the lock and re-enters via the env
    # marker. Same lockfile as redeploy/dev-up — one mutex for the whole
    # daemon-lifecycle surface.
    if [ "${AGENTRY_DEPLOY_LOCK_HELD:-0}" != "1" ]; then
        LOCK_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/agentry"
        mkdir -p "$LOCK_DIR"
        exec 200>"$LOCK_DIR/deploy.lock"
        if ! flock -n 200; then
            echo "dev-down: another deploy operation is in progress (holder: $(cat "$LOCK_DIR/deploy.holder" 2>/dev/null || echo unknown)); aborting" >&2
            exit 1
        fi
        echo "pid=$$ recipe=dev-down at=$(date -u +%FT%TZ)" > "$LOCK_DIR/deploy.holder"
    fi
    for svc in orchestratord dashboard; do
      pidfile=/tmp/agentry-$svc.pid
      if [ -f $pidfile ]; then
        pid=$(cat $pidfile)
        kill $pid 2>/dev/null || true
        rm -f $pidfile
        echo "stopped $svc ($pid)"
      fi
    done
    # Kill any stray agentry agent containers
    podman ps --filter "label=agentry.brief" -q | xargs -r podman stop -t 1
    podman ps -a --filter "label=agentry.brief" -q | xargs -r podman rm

# Atomic full-fleet redeploy: rebuild the daemon + ALL role-runner binaries from one commit, assert every runner's --version SHA == git HEAD, then start the daemon last (refs #713).
redeploy:
    #!/usr/bin/env bash
    set -euo pipefail
    # Deploy mutex (#1844): two captain sessions firing `just redeploy` on the
    # same quiescence event interleave dev-down/dev-up and double-boot the
    # daemon (two live orchestratords consuming one intake stream — the
    # brf_work_1829 abort + ref-lock collision). The flock serializes the
    # whole critical section (in-flight preflight through daemon-marker
    # verification); the second caller aborts loudly instead of waiting,
    # because a blocked redeploy is a decision point, not a queue. The fd is
    # held for the life of this recipe (released on exit, success or failure);
    # AGENTRY_DEPLOY_LOCK_HELD re-enters the nested dev-down/dev-up calls.
    LOCK_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/agentry"
    mkdir -p "$LOCK_DIR"
    exec 200>"$LOCK_DIR/deploy.lock"
    if ! flock -n 200; then
        echo "redeploy: another deploy operation is in progress (holder: $(cat "$LOCK_DIR/deploy.holder" 2>/dev/null || echo unknown)); aborting" >&2
        exit 1
    fi
    echo "pid=$$ recipe=redeploy at=$(date -u +%FT%TZ)" > "$LOCK_DIR/deploy.holder"
    export AGENTRY_DEPLOY_LOCK_HELD=1
    # nullglob: zero-match globs expand to empty, NOT to a literal — guards the
    # uniformity fence below from silently passing on an empty ~/.local/bin/.
    shopt -s nullglob
    # sccache bypass: host ~/.cargo/config.toml typically points rustc-wrapper
    # at a cross-team sccache redis backend that may be unreachable at redeploy
    # time. The agentry canonical sccache (agentry-sccache-redis) is container-
    # network-scoped and not host-reachable. Empty RUSTC_WRAPPER disables the
    # wrapper for THIS recipe's cargo invocations only — keeps the redeploy
    # resilient regardless of which sccache backend is healthy on the host.
    export RUSTC_WRAPPER=
    # 1. Capture the target basis.
    HEAD=$(git rev-parse HEAD)
    echo "redeploy: target basis $HEAD"
    pass_file="${HOME}/.config/agentry/redis.password"
    # 2. In-flight brief preflight (#1517): refuse to dev-down while any brief
    #    is in flight. dev-down hard-kills the daemon + agent containers and
    #    bypasses the DaemonRestartedDuringExecution reattach path, so an
    #    in-flight brief is orphaned rather than gracefully resumed. A brief is
    #    in flight when its :state is non-terminal OR — the orphan-class window
    #    the old inline `KEYS agentry:brief:*:state` scan was blind to — it has
    #    a :body but no :state yet (accepted at intake, first FSM projection not
    #    landed). That blind spot orphaned #1476/#1477 (spawn-side: #1514).
    #    `orchestrator inflight` classifies both from one source shared with the
    #    reaper and resolves redis via Config::load (redis.password -> 6380, the
    #    daemon's canonical path), so no port/password is hardcoded here. Build
    #    orchestrator from HEAD first: the installed binary is still the old one
    #    until dev-up rebuilds the workspace below, so without this the check
    #    would run pre-fix logic on the very first redeploy after this lands.
    #    Exit 0 = quiescent, 3 = in flight (abort unless AGENTRY_REDEPLOY_FORCE=1),
    #    anything else = scan failed -> degraded (skip), matching the old
    #    pass-file-missing path.
    cargo build --release --bin orchestrator --locked
    inflight_rc=0
    ./target/release/orchestrator inflight || inflight_rc=$?
    case "$inflight_rc" in
        0)
            echo "redeploy: no briefs in flight; safe to dev-down"
            ;;
        3)
            if [ "${AGENTRY_REDEPLOY_FORCE:-0}" != "1" ]; then
                echo "redeploy: brief(s) in flight; aborting (run 'orchestrator abort --all' first, OR set AGENTRY_REDEPLOY_FORCE=1 to override)" >&2
                exit 1
            fi
            echo "redeploy: brief(s) in flight; AGENTRY_REDEPLOY_FORCE=1 active, proceeding (briefs will orphan)" >&2
            ;;
        *)
            echo "redeploy: in-flight preflight scan failed (rc=$inflight_rc) — degraded mode, skipping check" >&2
            ;;
    esac
    # 3. Quiesce: stop the running daemon + dashboard (dev-down tolerates nothing running).
    #    `200>&-` closes the deploy-lock fd for the nested recipe so podman's
    #    long-lived helpers (aardvark-dns, rootlessport, conmon) spawned under
    #    it cannot inherit the flock — the 2026-06-12 stale-lock incident: the
    #    recipe died, but its grandchildren held the lock forever (#1969).
    just dev-down 200>&-
    # 4. Build + install ALL role-runner binaries in ONE atomic step. --bins
    #    installs every binary target in agentry-role-runtime, so no runner can
    #    be silently skipped (structural fix for the 2-of-14 bug).
    cargo install --path crates/agentry-role-runtime --bins --root ~/.local --locked
    # 4b. Build + install ALL coder-precommit tooling binaries in the SAME atomic
    #     step. dead-pub-check, ac-verifier, ac-verifier-gemini,
    #     ac-verifier-openai-compat, and ship are bind-mounted into coder/verifier
    #     containers; a stale (or missing) one is the #2037 silent post-redeploy
    #     breakage class — redeploy rebuilt only agentry-role-runtime, so these
    #     tooling binaries kept whatever was last hand-installed (the
    #     ac-verifier-openai-compat-missing incident). --bins installs every
    #     binary target so none can be silently skipped, mirroring the runner
    #     install above; set -euo aborts the redeploy if the build fails, and the
    #     presence check below guards a zero-output install.
    cargo install --path crates/coder-precommit --bins --root ~/.local --locked
    for bin in dead-pub-check ac-verifier ac-verifier-gemini ac-verifier-openai-compat ship; do
        [ -x ~/.local/bin/"$bin" ] || { echo "redeploy: coder-precommit binary $bin missing after install" >&2; echo "redeploy: aborting WITHOUT starting the daemon" >&2; exit 1; }
    done
    echo "redeploy: installed coder-precommit tooling binaries (dead-pub-check, ac-verifier*, ship)"
    # 5. Converge the durable substrate toward the committed SubstrateSpec
    #    (RFC §6 step 6 — `provisioning up`). Idempotent: an existing instance
    #    reports ALREADY CONVERGED. Plumbing convergence is delegated/self-healed
    #    (§3.4 — `up` ensures existence; it does NOT reimplement a K3s reconcile
    #    loop, so it will not recreate a drifted-but-present instance — the verify
    #    gate below is what catches drift). `provisioning` is built from HEAD
    #    inline (like `orchestrator` above); dev-up's workspace `build` dep
    #    rebuilds it again at step 8. The redis auth secret resolves via the
    #    SecretSource FileSource (RFC §6.1); absent → R1 degrades on NOAUTH.
    cargo build --release -p provisioning-cli --locked
    pw_arg=()
    if [ -f "$pass_file" ]; then
        pw_arg=(--redis-password-file "$pass_file")
    else
        echo "redeploy: $pass_file missing — provisioning up/verify run without the redis auth secret (R1 degrades on NOAUTH)" >&2
    fi
    ./target/release/provisioning up \
        --spec provisioning/agentry.substrate.json \
        "${pw_arg[@]}" \
        || { echo "redeploy: provisioning up FAILED to converge the substrate — aborting WITHOUT starting the daemon" >&2; exit 1; }
    # 6. Verify — the RFC §6 step 7 HARD GATE (§9 ProvisionCheck battery).
    #    Behavioral, not existence-based: R1/R2/R3 redis (auth-aware round-trip,
    #    policy-vs-model catching the #1268/#1270 ENOSPC class, trio-distinct),
    #    N1 inter-container DNS, M1 meili, I1/I2 images; plus the deploy-context
    #    checks folded in by --basis — U1 (every installed *-runner --version
    #    .sha == HEAD, with the #713 zero-runner-glob abort, replacing the prior
    #    inline shell fence) and D1 (the instance lock is free — the #1866
    #    double-daemon guard; dev-down above released it). A `Fail` aborts
    #    WITHOUT starting the daemon; `Degraded` (the auth'd state redis NOAUTH
    #    on R2/R3, the DNS-only sccache) is non-fatal (exit 0).
    ./target/release/provisioning verify \
        --basis "$HEAD" \
        --spec provisioning/agentry.substrate.json \
        --runner-dir "$HOME/.local/bin" \
        --state-dir "$(dirname "$pass_file")" \
        "${pw_arg[@]}" \
        || { echo "redeploy: SUBSTRATE/FLEET VERIFY FAILED (RFC §6 step 7 hard gate) — aborting WITHOUT starting the daemon" >&2; exit 1; }
    echo "redeploy: substrate + fleet verified at sha $HEAD"
    # 7. Start the daemon + dashboard LAST (RFC §6 step 8). dev-up's `build` dep
    #    rebuilds the workspace release binaries from the same HEAD tree, reseeds,
    #    and starts orchestratord + dashboard. `200>&-` keeps the deploy-lock fd
    #    out of every long-lived child (see step 3, #1969).
    just dev-up 200>&-
    # 8. Daemon uniformity fence (RFC §6 step 9 — post-boot D1 marker): wait for
    #    the new daemon to write its boot
    #    marker, then read agentry:daemon:build_provenance from Redis and
    #    assert .sha == HEAD. dev-up backgrounds the daemon and returns after
    #    a 1-second smoke sleep, so the operator otherwise has no proof the
    #    daemon actually booted from the expected commit. If the marker is
    #    absent, unparseable, or mismatched, exit non-zero so the operator
    #    does not believe the fleet is live.
    LOG="${XDG_STATE_HOME:-$HOME/.local/state}/agentry/orchestratord.log"
    booted=false
    for _ in $(seq 1 20); do
        if grep -q 'signing key loaded' "$LOG" 2>/dev/null; then
            booted=true
            break
        fi
        sleep 0.5
    done
    if [ "$booted" != "true" ]; then
        echo "redeploy: daemon did not log 'signing key loaded' within 10s — boot likely failed" >&2
        tail -20 "$LOG" >&2 || true
        exit 1
    fi
    if [ -f "$pass_file" ]; then
        marker=$(redis-cli -p 6380 -a "$(cat "$pass_file")" --no-auth-warning GET agentry:daemon:build_provenance 2>/dev/null || true)
        marker_sha=$(printf '%s' "$marker" | jq -r '.sha // empty' 2>/dev/null || true)
        if [ -z "$marker_sha" ]; then
            echo "redeploy: daemon BuildProvenance marker missing or unparseable in Redis" >&2
            exit 1
        fi
        if [ "$marker_sha" != "$HEAD" ]; then
            echo "redeploy: DAEMON BASIS MISMATCH — marker sha=$marker_sha expected=$HEAD" >&2
            exit 1
        fi
        echo "redeploy: verified daemon marker sha=$marker_sha"
    else
        echo "redeploy: $pass_file missing — skipping post-boot daemon SHA verify (degraded)" >&2
    fi
    # 9. Release the pending-redeploy admission hold (RFC §6 step 10). The
    #    marker was set to drain the fleet FOR this redeploy; leaving it latched
    #    starves intake silently across every subsequent boot (captain cancel
    #    does not clear it either — #1969). DEL is idempotent: a no-marker
    #    redeploy is a no-op here.
    if [ -f "$pass_file" ]; then
        if redis-cli -p 6380 -a "$(cat "$pass_file")" --no-auth-warning DEL agentry:pending_redeploy >/dev/null 2>&1; then
            echo "redeploy: pending-redeploy marker cleared"
        else
            echo "redeploy: WARNING — could not clear agentry:pending_redeploy; intake admission stays held until it is DELed manually" >&2
        fi
    else
        echo "redeploy: $pass_file missing — cannot clear pending-redeploy marker; if one is set, intake admission stays held" >&2
    fi
    echo "redeploy: fleet uniformly at sha $HEAD"

# Follow orchestratord logs
logs:
    tail -f "${XDG_STATE_HOME:-$HOME/.local/state}/agentry/orchestratord.log"

# Logs for dashboard
logs-dash:
    tail -f /tmp/agentry-dashboard.log

# Verify M0: echo agent end-to-end on real infra
verify-M0:
    #!/usr/bin/env bash
    set -euo pipefail
    ./target/release/orchestrator submit examples/verify-M0.json
    echo "Brief submitted. Waiting for verdict..."
    sleep 5
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1

# Verify M8-chain: brief A's payload.next_brief_ref triggers brief B.
verify-M8-chain:
    #!/usr/bin/env bash
    set -euo pipefail
    # Stage brief B where orchestratord will find it (absolute path, matches chain-A's next_brief_ref).
    cp examples/verify-M8-chain-B.json /tmp/agentry-verify-m8-chain-b.json
    ./target/release/orchestrator submit examples/verify-M8-chain-A.json
    echo "Submitted A. Waiting for chain..."
    sleep 8
    echo "--- last 2 verdicts (expect brf_verify_m8_chain_a + brf_verify_m8_chain_b, both shipped) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 2
    echo ""
    got_b=$(redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 5 | grep -c 'brf_verify_m8_chain_b' || true)
    got_a=$(redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 5 | grep -c 'brf_verify_m8_chain_a' || true)
    [ "$got_a" -gt 0 ] && [ "$got_b" -gt 0 ] && echo "M8-chain verify PASS" || (echo "M8-chain verify FAIL (a=$got_a b=$got_b)"; exit 1)

# Verify M8-webhook: POST /submit with shared-secret token -> brief flows.
# Requires AGENTRY_WEBHOOK__SECRET set in dashboard env AND passed to curl.
verify-M8-webhook:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -z "${AGENTRY_WEBHOOK__SECRET:-}" ]; then
        echo "AGENTRY_WEBHOOK__SECRET not set; generating one for this run"
        export AGENTRY_WEBHOOK__SECRET=$(openssl rand -hex 16)
        echo "regen'd: $AGENTRY_WEBHOOK__SECRET"
        echo "NOTE: orchestratord/dashboard must also have this in their env; restart with it set"
        exit 2
    fi
    echo "--- POST /submit with bad token (expect 401) ---"
    code=$(curl -sS -o /dev/null -w "%{http_code}" \
        -H "X-Agentry-Token: WRONG" \
        -H "Content-Type: application/json" \
        --data-binary @examples/verify-M8-webhook.json \
        http://localhost:${AGENTRY_DASHBOARD__PORT}/submit)
    [ "$code" = "401" ] && echo "bad token -> 401 OK" || (echo "expected 401, got $code"; exit 1)
    echo "--- POST /submit with good token (expect 200) ---"
    resp=$(curl -sS -X POST \
        -H "X-Agentry-Token: $AGENTRY_WEBHOOK__SECRET" \
        -H "Content-Type: application/json" \
        --data-binary @examples/verify-M8-webhook.json \
        http://localhost:${AGENTRY_DASHBOARD__PORT}/submit)
    echo "$resp"
    sleep 5
    echo "--- verdict (expect kind=shipped for brf_verify_m8_webhook) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 3 | grep -q 'brf_verify_m8_webhook' && echo "M8-webhook verify PASS" || (echo "M8-webhook verify FAIL"; exit 1)

# Verify M7: shipper opens a real PR on yg/agentry-toy.
# Requires GITEA_TOKEN in orchestratord's env (via keepassxc gitea/agency.lab).
verify-M7:
    #!/usr/bin/env bash
    set -euo pipefail
    ./target/release/orchestrator submit examples/verify-M7.json
    echo "Brief submitted. Waiting for shipper to clone/push/PR..."
    sleep 15
    echo "--- verdict (expect kind=shipped) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1
    echo "--- trace ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m7:trace - +
    echo "--- trace must have 'PR opened' with html_url ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m7:trace - + \
        | grep -q 'PR opened' && echo "M7 verify PASS" || (echo "M7 verify FAIL"; exit 1)

# Verify M6: synthesizer narrows coder's fs:write scope via permit_overrides.
verify-M6:
    #!/usr/bin/env bash
    set -euo pipefail
    ./target/release/orchestrator submit examples/verify-M6.json
    echo "Brief submitted. Waiting for broker to block out-of-scope write..."
    sleep 6
    echo "--- verdicts for this brief (expect last = permit_violation with fs:write reason) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 3
    echo "--- trace ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m6:trace - +
    echo ""
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 2 \
        | grep -q 'fs:write scope denied' && echo "M6 verify PASS" || (echo "M6 verify FAIL — expected narrow-scope denial"; exit 1)

# Verify M5b: Claude Max via the host `claude` CLI — no Anthropic API spend.
# Requires: host claude binary + ~/.claude/.credentials.json present (OAuth login done).
verify-M5b:
    #!/usr/bin/env bash
    set -euo pipefail
    ./target/release/orchestrator submit examples/verify-M5b.json
    echo "Brief submitted. Waiting for Claude Max reply (can take ~10s)..."
    sleep 15
    echo "--- verdict (expect kind=shipped) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1
    echo "--- trace ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m5b:trace - +
    echo "--- reply must contain 'pong' ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m5b:trace - + \
        | grep -qi 'reply":"pong' && echo "M5b verify PASS" || (echo "M5b verify FAIL"; exit 1)

# Verify M5a: call xAI Grok from inside a container; emit a reply event.
# Requires XAI_API_KEY in orchestratord's env at startup.
verify-M5a:
    #!/usr/bin/env bash
    set -euo pipefail
    ./target/release/orchestrator submit examples/verify-M5a.json
    echo "Brief submitted. Waiting for Grok reply..."
    sleep 10
    echo "--- verdict (expect kind=shipped) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1
    echo "--- trace ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m5a:trace - +
    echo "--- reply must contain 'pong' ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m5a:trace - + \
        | grep -qi '"reply":"pong' && echo "M5a verify PASS" || (echo "M5a verify FAIL"; exit 1)

# Verify M4: speaker emits a Message; listener receives it via team_context.
verify-M4:
    #!/usr/bin/env bash
    set -euo pipefail
    ./target/release/orchestrator submit examples/verify-M4.json
    echo "Brief submitted. Waiting for team to complete..."
    sleep 8
    echo "--- verdict (expect kind=shipped) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1
    echo "--- trace events ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m4:trace - +
    echo "--- listener must have a 'received_from=speaker-agent' event ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m4:trace - + \
        | grep -q 'received_from":"speaker-agent' && echo "M4 verify PASS" || (echo "M4 verify FAIL"; exit 1)

# Verify M3: naughty agent attempts an unauthorized tool call; broker kills it.
verify-M3:
    #!/usr/bin/env bash
    set -euo pipefail
    ./target/release/orchestrator submit examples/verify-M3.json
    echo "Brief submitted. Waiting for broker to kill the naughty agent..."
    sleep 6
    echo "--- verdict (expect kind=permit_violation) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1
    echo "--- audit stream (should record the unauthorized attempt) ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XRANGE agentry:brief:brf_verify_m3:audit - +
    echo ""
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1 \
        | grep -q '"kind":"permit_violation"' && echo "M3 verify PASS" || (echo "M3 verify FAIL — expected permit_violation"; exit 1)

# Verify M2: create a role + team via dashboard forms, run a brief on them.
verify-M2:
    #!/usr/bin/env bash
    set -euo pipefail
    # 1. Create "printer" role via POST /roles (dashboard must be running).
    curl -sS -X POST "http://localhost:${AGENTRY_DASHBOARD__PORT}/roles" \
        --data-urlencode "name=printer" \
        --data-urlencode "model=" \
        --data-urlencode "image=localhost/agentry/echo-agent:v1" \
        --data-urlencode "substrate_class=podman" \
        --data-urlencode "system_prompt=" \
        --data-urlencode "binaries_csv=" \
        --data-urlencode "tool_allowlist_csv=" \
        --data-urlencode "permit_scope_lines=net:deny:*" \
        --data-urlencode "mcp_servers_json=" \
        -o /dev/null -w "POST /roles -> HTTP %{http_code} (expect 303)\n"
    # 2. Create "printer-team" referencing the printer role.
    curl -sS -X POST "http://localhost:${AGENTRY_DASHBOARD__PORT}/teams" \
        --data-urlencode "name=printer-team" \
        --data-urlencode "roles_csv=printer" \
        --data-urlencode "graph_lines=" \
        --data-urlencode "terminal_role=printer" \
        --data-urlencode "max_retries=0" \
        -o /dev/null -w "POST /teams -> HTTP %{http_code} (expect 303)\n"
    # 3. Confirm records visible on dashboard listing pages.
    echo "--- /roles contains 'printer'? ---"
    curl -sS "http://localhost:${AGENTRY_DASHBOARD__PORT}/roles" | grep -c ">printer<" || (echo "NOT FOUND"; exit 1)
    echo "--- /teams contains 'printer-team'? ---"
    curl -sS "http://localhost:${AGENTRY_DASHBOARD__PORT}/teams" | grep -c ">printer-team<" || (echo "NOT FOUND"; exit 1)
    # 4. Submit the M2 brief (team: printer-team).
    ./target/release/orchestrator submit examples/verify-M2.json
    echo "Brief submitted. Waiting for verdict..."
    sleep 5
    echo "--- verdict ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1
    echo "M2 verify PASS"

# Verify M1: replay a brief and check the dashboard renders it.
verify-M1:
    #!/usr/bin/env bash
    set -euo pipefail
    ./target/release/orchestrator submit examples/verify-M1.json
    echo "Brief submitted. Waiting for verdict..."
    sleep 5
    echo "--- verdict on Redis ---"
    redis-cli -h 127.0.0.1 -p 6380 -a "$AGENTRY_REDIS_PASSWORD" --no-auth-warning XREVRANGE agentry:verdicts + - COUNT 1
    echo ""
    echo "--- dashboard index reachable? ---"
    curl -sS http://localhost:${AGENTRY_DASHBOARD__PORT}/healthz
    echo ""
    echo "--- index HTML contains brf_verify_m1? ---"
    curl -sS http://localhost:${AGENTRY_DASHBOARD__PORT}/ | grep -c "brf_verify_m1" || (echo "NOT FOUND"; exit 1)
    echo "M1 verify PASS"

# Tail verdicts stream
verdicts:
    redis-cli -u "$AGENTRY_REDIS__URL" XREAD COUNT 20 STREAMS agentry:verdicts 0

# Kill all active briefs (kill switch)
abort-all:
    ./target/release/orchestrator abort --all

# Clean everything
clean:
    just dev-down
    cargo clean
    redis-cli -u "$AGENTRY_REDIS__URL" KEYS 'agentry:*' | xargs -r redis-cli -u "$AGENTRY_REDIS__URL" DEL

# Install the always-on ftrace SIGKILL/OOM attributor on this host.
# Must run as root. Installs the drain script, systemd unit, and logrotate
# drop-in, then enables and starts the service. Idempotent.
# See ops/observability/README.md for the full runbook.
observability-install:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "$(id -u)" -ne 0 ]; then
        echo "must run as root" >&2
        exit 1
    fi
    install -m 0755 ops/observability/sigkill-trace.sh /usr/local/sbin/sigkill-trace.sh
    install -m 0644 ops/observability/sigkill-trace.service /etc/systemd/system/sigkill-trace.service
    install -m 0644 ops/observability/sigkill-trace.logrotate /etc/logrotate.d/agentry-sigkill-trace
    systemctl daemon-reload
    systemctl enable --now sigkill-trace
    # A4: journald drop-in — explicit caps + retention floor + LineMax + rate-limit waiver
    mkdir -p /etc/systemd/journald.conf.d
    install -m 0644 ops/observability/journald-agentry.conf /etc/systemd/journald.conf.d/20-agentry.conf
    # A3: logrotate drop-in — substitute the daemon user from the invoking user
    DAEMON_USER="${SUDO_USER:-$(logname)}"
    DAEMON_GROUP="$(id -gn "$DAEMON_USER")"
    DAEMON_HOME="$(eval echo ~"$DAEMON_USER")"
    sed "s@AGENTRY_HOME@${DAEMON_HOME}@g; s@AGENTRY_USER@${DAEMON_USER}@g; s@AGENTRY_GROUP@${DAEMON_GROUP}@g" \
        ops/observability/agentry-orchestratord.logrotate > /etc/logrotate.d/agentry-orchestratord
    chmod 0644 /etc/logrotate.d/agentry-orchestratord
    systemctl restart systemd-journald

# Refresh the host-side binary cache used by role containers to install
# cfdb + graph-specs + sccache without recompiling from git at spawn. Operator-invoked
# after bumping either tool via `cargo install --git ... --force --root ~/.local`.
# See docs/captain-doctrine.md "Binary cache refresh (post-#589)" and yg/agentry#589.
#
# sccache (#1673): the rust:1.96 image's apt `sccache` is built WITHOUT the redis
# backend ("Redis: false"), so it silently ignores SCCACHE_REDIS_ENDPOINT and
# caches to a cold container-local disk dir — the fleet never used agentry-sccache-redis.
# The host `~/.cargo/bin/sccache` is a full build (Redis: true); reviewer-mechanical
# installs it from this cache to shadow the apt one (/usr/local/bin > /usr/bin on PATH).
refresh-binary-cache:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p ~/.local/share/agentry/cache/binaries
    install -m 0755 ~/.cargo/bin/cfdb ~/.local/share/agentry/cache/binaries/cfdb
    install -m 0755 ~/.cargo/bin/graph-specs ~/.local/share/agentry/cache/binaries/graph-specs
    install -m 0755 ~/.cargo/bin/cargo-machete ~/.local/share/agentry/cache/binaries/cargo-machete
    install -m 0755 ~/.cargo/bin/sccache ~/.local/share/agentry/cache/binaries/sccache
    sccache --version 2>/dev/null | grep -qi 'redis: true' || sccache --help 2>/dev/null | grep -qi 'redis:.*true' || echo "WARNING: host sccache lacks the redis backend (Redis: false) — reviewer-mechanical will not hit agentry-sccache-redis"
    echo "binary cache refreshed at ~/.local/share/agentry/cache/binaries/ (cfdb, graph-specs, cargo-machete, sccache)"
    ls -la ~/.local/share/agentry/cache/binaries/
