#!/usr/bin/env bash
# Local arch check — identical semantics to .gitea/workflows/arch.yml.
# Run this before pushing to surface spec drift and ban-rule violations
# without waiting for CI.
#
# Requirements on $PATH:
#   - cfdb (install: cargo install --git https://agency.lab:3000/yg/cfdb.git --rev $(cat .cfdb/cfdb.rev) --locked cfdb-cli)
#   - graph-specs (install: cargo install --git https://agency.lab:3000/yg/graph-specs-rust.git --rev $(cat .cfdb/graph-specs.rev) --locked application)

set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

# INV-back-link: INV-brief_state_stream-stream-not-callback
#   enforced-by graph-specs L1 (## EventSource H2 ↔ pub trait EventSource
#   in crates/orchestrator-runtime/src/lifecycle_ports.rs:67). The EventSource
#   concept (## heading ⟷ pub trait) is the permanent contract — concept-level
#   equivalence; the signature is prose now (specs/dialect.md).
echo "==> graph-specs check (concept-level equivalence)"
graph-specs check --specs specs/concepts/ --code crates/

echo "==> Phase 1a: dead-code detection (clippy)"
cargo clippy --workspace --all-targets -- -D dead_code

echo "==> Phase 1b: unused-dependency detection (cargo machete)"
cargo machete

echo "==> cfdb extract (x-ray the workspace)"
DB_DIR="${CFDB_DB_DIR:-/tmp/agentry-cfdb-db-local}"
mkdir -p "$DB_DIR"
rm -rf "$DB_DIR"
cfdb extract --workspace . --db "$DB_DIR" --keyspace agentry

if compgen -G ".cfdb/queries/*.cypher" > /dev/null; then
    echo "==> cfdb violations (ban rules)"
    # arch-ban-git-operator-workspace-literal.cypher is included in this sweep (G7 drain).
    # arch-ban-blocking-forge-http-in-apply-ok-transition.cypher is included in this sweep (#1083 A1).
    fail=0
    for rule in .cfdb/queries/*.cypher; do
        printf '  rule: %s ... ' "$(basename "$rule")"
        # Capture combined output regardless of cfdb's exit code (older
        # cfdb versions return non-zero on EmptyResult warnings even when
        # violations=0). Decision is based on the parsed violations count,
        # not pipefail propagation.
        out=$(cfdb violations --db "$DB_DIR" --keyspace agentry --rule "$rule" 2>&1 || true)
        count=$(printf '%s\n' "$out" | sed -nE 's/^violations:[[:space:]]+([0-9]+).*/\1/p' | head -n1)
        if [ "${count:-}" = "0" ]; then
            echo "ok"
        else
            echo "FAIL"
            printf '%s\n' "$out"
            fail=1
        fi
    done
    if [ "$fail" -ne 0 ]; then
        echo "==> one or more ban rules triggered"
        exit 1
    fi
else
    echo "==> cfdb queries directory empty — no ban rules to run yet"
fi

if compgen -G ".cfdb/queries/arch-dead-*.cypher" > /dev/null; then
    echo "==> Phase 2: cfdb dead-symbol rules (arch-dead-*.cypher)"
    dead_fail=0
    for rule in .cfdb/queries/arch-dead-*.cypher; do
        printf '  rule: %s ... ' "$(basename "$rule")"
        out=$(cfdb violations --db "$DB_DIR" --keyspace agentry --rule "$rule" 2>&1 || true)
        count=$(printf '%s\n' "$out" | sed -nE 's/^violations:[[:space:]]+([0-9]+).*/\1/p' | head -n1)
        if [ "${count:-}" = "0" ]; then
            echo "ok"
        else
            echo "FAIL"
            printf '%s\n' "$out"
            dead_fail=1
        fi
    done
    if [ "$dead_fail" -ne 0 ]; then
        echo "==> one or more arch-dead rules triggered"
        exit 1
    fi
else
    echo "==> no arch-dead rules yet (scaffold)"
fi

BRIEF_SEQUENCER_RS="crates/orchestrator-runtime/src/brief_sequencer.rs"
BRIEF_EXEC_RS="crates/orchestrator-runtime/src/brief_execution_driver.rs"
echo "==> projector dedicated-connection fence (brief_sequencer.rs)"
# The agent-state projector MUST be spawned with a dedicated connection
# (redis_io::connect), not a clone of the daemon's dispatch
# ConnectionManager — its continuous blocking XREAD sharing one
# multiplexed socket with the main brief loop's blocking XREAD
# client-side-serializes both readers (#748/#776). cfdb cannot express
# this data-flow constraint (the :CallSite receiver-type limitation
# documented in arch-ban-podman-outside-spawner.cypher:30-31), so it is
# a text-pattern grep here, consistent with how arch-check.sh already
# augments the cfdb rules.
projector_clone_spawn=$(grep -nE 'projector::run' "$BRIEF_SEQUENCER_RS" | grep 'conn.clone()' || true)
if [ -n "$projector_clone_spawn" ]; then
    echo "FAIL: the agent-state projector is spawned from a cloned connection in $BRIEF_SEQUENCER_RS:"
    printf '%s\n' "$projector_clone_spawn"
    echo "the agent-state projector MUST own a dedicated connection (redis_io::connect), not conn.clone() — see #748/#776"
    exit 1
fi

echo "==> intake dedicated-connection fence (brief_sequencer.rs)"
# The intake loop's blocking read_next_brief (XREAD BLOCK 5000) MUST run on a
# dedicated IntakeConn, never the dispatch `conn` it clones into every
# handle_brief. A blocking XREAD on the shared multiplexed socket
# client-side-serializes every per-step dispatch read behind the 5s block —
# the 2026-05-29 ~5s/step dispatch latency. The IntakeConn newtype makes this
# compiler-enforced (the shared ConnectionManager cannot be passed to a
# blocking reader); this grep is the load-bearing belt-and-suspenders guard,
# mirroring the projector fence above. cfdb cannot express the data-flow (the
# :CallSite receiver-type limitation), though arch-ban-read-next-brief-callers.cypher
# DOES structurally pin the single call site. See monitoring.md ## IntakeConn.
# Whitespace/newline-tolerant: join lines first so a multiline-formatted
# `read_next_brief(\n    &mut conn, ...)` or spaced `( & mut conn )` can't slip
# past a single-line regex. The IntakeConn newtype is the primary (compile-time)
# defense; this grep is the belt-and-suspenders backstop.
intake_shared_conn=$(tr '\n' ' ' < "$BRIEF_SEQUENCER_RS" | grep -oE 'read_next_brief\( *& *mut +conn\b' || true)
if [ -n "$intake_shared_conn" ]; then
    echo "FAIL: the intake blocking read runs on the shared dispatch conn in $BRIEF_SEQUENCER_RS:"
    printf '%s\n' "$intake_shared_conn"
    echo "the intake loop's read_next_brief MUST use a dedicated IntakeConn (redis_io::IntakeConn::connect), not the dispatch conn cloned into handle_brief — see monitoring.md ## IntakeConn + the 2026-05-29 ~5s/step latency"
    exit 1
fi
if ! grep -q 'IntakeConn::connect' "$BRIEF_SEQUENCER_RS"; then
    echo "FAIL: $BRIEF_SEQUENCER_RS does not construct a dedicated IntakeConn::connect:"
    echo "the intake loop MUST open a dedicated IntakeConn for its blocking XREAD — see monitoring.md ## IntakeConn"
    exit 1
fi

echo "==> intake cursor persistence fence (brief_sequencer.rs)"
# #712: the daemon intake loop MUST resolve + persist an intake cursor
# (STREAM_INTAKE_CURSOR_KEY) rather than starting from a bare unpersisted
# "$". A "$"-only start silently drops any brief XADDed in the daemon's
# boot window or while it was down (restart gap) — there is no persisted
# cursor that survives the restart. This extends the $-cursor anti-pattern
# coverage (arch-ban-dollar-literal-in-lifecycle-redis.cypher already
# fences lifecycle_redis.rs) to brief_sequencer.rs. cfdb cannot express "this loop
# loads + persists this key", so it is a text-pattern grep here, consistent
# with the reaper/projector fences above.
if ! grep -q 'STREAM_INTAKE_CURSOR_KEY' "$BRIEF_SEQUENCER_RS"; then
    echo "FAIL: $BRIEF_SEQUENCER_RS does not reference STREAM_INTAKE_CURSOR_KEY:"
    echo "the intake loop MUST load + persist an intake cursor (STREAM_INTAKE_CURSOR_KEY) so a restart resumes after the last consumed brief, not from a bare unpersisted \"\$\" — see #712"
    exit 1
fi

echo "==> translator RoleStarted-emit fence (lifecycle_ports.rs)"
# S1b: the translator MUST emit BriefEvent::RoleStarted for a non-coder
# topology entry node so the brief leaves Submitted (the spawn-side
# symmetry of CoderStarted for a coder entry). A spawned-arm that lost
# the RoleStarted emit would silently strand every non-coder-entry
# topology (e.g. agentry-self-dream-v0, agentry-null-v0) in Submitted.
# cfdb cannot express "this match arm emits this variant", so it is a
# text-pattern grep here, consistent with the reaper/projector fences
# above. The all-topology-shapes contract test
# (groups/lifecycle_fsm/fsm_entry_all_topologies.rs) is the behavioral
# fence; this grep catches the emit being deleted at PR time.
LIFECYCLE_PORTS_RS="crates/orchestrator-runtime/src/lifecycle_ports.rs"
if ! grep -q 'BriefEvent::RoleStarted' "$LIFECYCLE_PORTS_RS"; then
    echo "FAIL: $LIFECYCLE_PORTS_RS does not emit BriefEvent::RoleStarted:"
    echo "the translator MUST emit RoleStarted for a non-coder topology entry node so it leaves Submitted (mirrors CoderStarted) — see S1b dreaming restructure"
    exit 1
fi

echo "==> ConnectionManager-in-lifecycle-ports fence (lifecycle_ports.rs)"
# RFC v4 step 9a: the lifecycle ports describe ABSTRACT contracts.
# Leaking `ConnectionManager` (a concrete redis crate type) through
# their signatures destroys the abstraction the RFC v4 cleavage
# introduced. cfdb's `:Use` model is unavailable, so the load-bearing
# guard is this text-grep — the sibling `arch-ban-connectionmanager-in-ports.cypher`
# is doctrine documentation that lights up only on Literal matches.
# Permitted: doc-comment mentions of `ConnectionManager` as backtick-
# quoted reference (the Clone-multiplexed rationale). Forbidden: bare
# `ConnectionManager` as a type identifier in a fn/method signature
# or as a struct field type.
cm_in_ports=$(grep -nE '\bConnectionManager\b' "$LIFECYCLE_PORTS_RS" | grep -vE '^\s*[0-9]+:\s*///|^\s*[0-9]+:\s*//' || true)
if [ -n "$cm_in_ports" ]; then
    echo "FAIL: ConnectionManager appears in $LIFECYCLE_PORTS_RS outside doc-comments:"
    printf '%s\n' "$cm_in_ports"
    echo "Lifecycle ports MUST NOT take or return ConnectionManager — leaking a concrete Redis type through a port signature destroys the abstraction. See RFC v4 step 9a + arch-ban-connectionmanager-in-ports.cypher."
    exit 1
fi

echo "==> dream_listener relay fence — no agentry:briefs XADD (dream_listener.rs)"
# S2b-2 cutover: the dream_listener is a pure anti-corruption relay — it
# emits a `brief_failed` trigger onto agentry:dreaming:triggers and the
# meta_captain_dispatcher composes + XADDs the meta-brief. The listener
# must NOT compose or XADD operational briefs anymore. cfdb cannot express
# "this file must not reference this stream key", so it is a text-pattern
# grep here, consistent with the reaper/projector/translator fences above.
DREAM_LISTENER_RS="crates/orchestrator-runtime/src/dream_listener.rs"
if grep -qE 'agentry:briefs|BRIEFS_STREAM' "$DREAM_LISTENER_RS"; then
    echo "FAIL: $DREAM_LISTENER_RS references agentry:briefs / BRIEFS_STREAM:"
    grep -nE 'agentry:briefs|BRIEFS_STREAM' "$DREAM_LISTENER_RS"
    echo "the dream_listener is a relay — brief composition + the agentry:briefs XADD belong to meta_captain_dispatcher (S2b dreaming restructure, single-ingress invariant)"
    exit 1
fi

echo "==> dream_listener triggers-emit fence — agentry:dreaming:triggers present (dream_listener.rs)"
# The relay's sole output is a `brief_failed` trigger onto the dreaming
# triggers stream. Assert the emit target survives — its loss would leave
# the listener silently dropping every Failed verdict.
if ! grep -qE 'agentry:dreaming:triggers|TRIGGERS_STREAM' "$DREAM_LISTENER_RS"; then
    echo "FAIL: $DREAM_LISTENER_RS does not emit onto agentry:dreaming:triggers:"
    echo "the relay MUST XADD a brief_failed trigger onto agentry:dreaming:triggers (TRIGGERS_STREAM) — see S2b-2 dreaming restructure"
    exit 1
fi

echo "==> meta_captain_dispatcher pure-composer fence — synthesize_meta_brief stays non-async (meta_captain_dispatcher.rs)"
# Brief Composition Boundary (S2b dreaming restructure): synthesize_meta_brief
# is a pure (failed_brief_id, target_repo) -> Brief composer with no
# ConnectionManager and no async. The dispatcher invokes it; the listener
# never composes. A composer that grew an `async fn` signature would be
# reaching for Redis again — re-entangling "what to dispatch" with "whether
# to dream". cfdb cannot express "this fn must not be async", so it is a
# text-pattern grep here.
META_DISPATCHER_RS="crates/orchestrator-runtime/src/meta_captain_dispatcher.rs"
if grep -qE 'async fn synthesize_meta_brief' "$META_DISPATCHER_RS"; then
    echo "FAIL: $META_DISPATCHER_RS declares synthesize_meta_brief as async:"
    grep -nE 'async fn synthesize_meta_brief' "$META_DISPATCHER_RS"
    echo "the composer MUST stay a pure non-async fn taking no ConnectionManager — see Brief Composition Boundary (dreaming.md)"
    exit 1
fi

echo "==> bake in-image-fetch fence — no host-clone staging (baker.rs)"
# RFC §5: baked binaries are fetched + compiled IN-IMAGE via `cargo install --git`
# with GITEA_TOKEN supplied as a BuildKit `--mount=type=secret` (the ra-query-binary
# doctrine, justfile:33-71). The #2132/#2133 deviation staged a HOST-SIDE clone into
# the build context (`COPY . /ctx`, then `cargo install --path /ctx/<tool>`) — which
# re-creates the very host-checkout dependency RFC §5's binary-cache retirement
# eliminates, and is not reproducible from a clean machine. cfdb cannot express "this
# string literal must not be emitted", so it is a text-pattern grep here, consistent
# with the reaper/projector/dream_listener fences above. Scoped to baker.rs src — the
# bake test asserts the *absence* of these markers and legitimately names them.
BAKER_RS="crates/provisioning-podman/src/baker.rs"
host_clone_bake=$(grep -nE 'COPY \. /ctx|cargo install --path /ctx' "$BAKER_RS" || true)
if [ -n "$host_clone_bake" ]; then
    echo "FAIL: host-clone build-context staging reintroduced in $BAKER_RS:"
    printf '%s\n' "$host_clone_bake"
    echo "the bake MUST fetch private source in-image via 'cargo install --git' with GITEA_TOKEN as a --mount=type=secret build-secret (justfile:33-71), NOT a host-side clone staged at /ctx — see RFC §5 / specs/concepts/provisioning.md ## BuilderRecipe"
    exit 1
fi

echo "==> INV ↔ fence bijection (brief_lifecycle + brief_state_stream)"
# Per RFC-verb-coverage-harvest.md §3: every INV-* in a claimed spec MUST
# be cited by a real fence (.cfdb/queries/*.cypher header OR an arch-check.sh
# inline reference) OR carry an inline [prose-only: <why>] waiver. Every
# back-link reference MUST resolve to a real INV-*. Zero tolerance — no
# baseline, no allowlist (per CLAUDE.md).
#
# Scoped first slice: only INV-brief_lifecycle-* and INV-brief_state_stream-*.
# As later context slices claim INV-<context>-*, extend the prefix set in this
# step (one-line PR per claim) — the meta-check widens with each context per
# RFC §6.4.

LIFECYCLE_SPEC="specs/concepts/brief_lifecycle.md"
STATE_STREAM_SPEC="specs/concepts/brief_state_stream.md"

# Forward direction: collect every INV-* bullet; each must have [prose-only:...]
# waiver in the same bullet block (from its marker to the next bullet marker).
# We use awk to split on bullet boundaries and check each block.
fwd_violations=$(awk '
    /^[[:space:]]*[-*][[:space:]]+INV-(brief_lifecycle|brief_state_stream)-[a-z0-9-]+:/ {
        if (inv_id != "" && !has_waiver) {
            print inv_id
        }
        # extract INV id by stripping everything before INV- and after the colon
        line = $0
        gsub(/^.*INV-/, "INV-", line)
        gsub(/:.*$/, "", line)
        inv_id = line
        has_waiver = 0
        next
    }
    inv_id != "" {
        # next top-level bullet marker — flush current block
        if (/^[[:space:]]*[-*][[:space:]]/) {
            if (!has_waiver) {
                print inv_id
            }
            inv_id = ""
            has_waiver = 0
            next
        }
        if (/\[prose-only:[[:space:]]*[^]]+\]/) {
            has_waiver = 1
        }
    }
    END {
        if (inv_id != "" && !has_waiver) {
            print inv_id
        }
    }
' "$LIFECYCLE_SPEC" "$STATE_STREAM_SPEC")

# Backward direction: collect every INV-(brief_lifecycle|brief_state_stream)-*
# reference in fence files; each must resolve to a real INV-* in the specs.
# Build the set of valid INV ids first.
valid_ids=$(grep -hE '^[[:space:]]*[-*][[:space:]]+INV-(brief_lifecycle|brief_state_stream)-[a-z0-9-]+:' \
    "$LIFECYCLE_SPEC" "$STATE_STREAM_SPEC" \
    | grep -oE 'INV-(brief_lifecycle|brief_state_stream)-[a-z0-9-]+')

# Scan fence files for back-link references (cypher rules + this script body).
# Exclude the spec files themselves and the INV declaration lines in this script.
bwd_violations=""
fence_refs=$(grep -rhE '\bINV-(brief_lifecycle|brief_state_stream)-[a-z0-9-]+\b' \
    .cfdb/queries/ scripts/arch-check.sh 2>/dev/null \
    | grep -oE '\bINV-(brief_lifecycle|brief_state_stream)-[a-z0-9-]+\b' \
    | sort -u || true)
# Refine fwd_violations: an INV-* excused by a real fence citation (INV-back-link
# in a cypher rule) needs no [prose-only:] waiver — the backward citation IS the
# forward proof. Filter out any fwd candidate that appears in fence_refs.
real_fwd_violations=""
for inv in $fwd_violations; do
    if ! printf '%s\n' "$fence_refs" | grep -qxF "$inv"; then
        real_fwd_violations="${real_fwd_violations}${inv}
"
    fi
done
fwd_violations="${real_fwd_violations%
}"

for ref in $fence_refs; do
    if ! printf '%s\n' "$valid_ids" | grep -qxF "$ref"; then
        bwd_violations="${bwd_violations}${ref}
"
    fi
done
bwd_violations="${bwd_violations%
}"

if [ -n "$fwd_violations" ] || [ -n "$bwd_violations" ]; then
    echo "FAIL: INV-fence bijection violations"
    if [ -n "$fwd_violations" ]; then
        echo "-- uncited INV-* (no fence, no waiver) --"
        printf '%s\n' "$fwd_violations"
    fi
    if [ -n "$bwd_violations" ]; then
        echo "-- dangling back-links (no matching INV-*) --"
        printf '%s\n' "$bwd_violations"
    fi
    echo "See RFC-verb-coverage-harvest.md §3. Either land a real enforced-by (cypher / Tier-0 / fence) or annotate the bullet with [prose-only: <why>]."
    exit 1
fi

# Seed ↔ rail constant equivalence (#1053) — jq-asserts seed/roles/ci-watcher-agentry-v1.json .name == CI_WATCHER_NODE_NAME literal so a rename of either drift surface fails arch-check at CI time, not at runtime when ci-watcher silently breaks.
jq -e '.name == "ci-watcher-agentry"' seed/roles/ci-watcher-agentry-v1.json > /dev/null || { echo "arch-check: seed/roles/ci-watcher-agentry-v1.json .name field diverged from CI_WATCHER_NODE_NAME constant in fsm_merge_status.rs — rename one and both must move in lockstep, see issue #1053"; exit 1; }

# precommit_gate.rs LOC ceiling (RFC #1094 ## D8 S1b) — prevent the fold target
# from becoming the new god-module. N=2100 derived from post-S1a actual + 20%
# rounded to nearest 50. Raising N requires a council-reviewed PR that argues
# the new value against further decomposition.
PRECOMMIT_GATE_MAX_LOC=2100
PRECOMMIT_GATE_LOC=$(wc -l < crates/agentry-role-runtime/src/precommit_gate.rs)
if [ "$PRECOMMIT_GATE_LOC" -gt "$PRECOMMIT_GATE_MAX_LOC" ]; then
  echo "arch-check: precommit_gate.rs is $PRECOMMIT_GATE_LOC LOC; ceiling is $PRECOMMIT_GATE_MAX_LOC. Decompose further or argue for a higher ceiling in a council-reviewed PR. See .audits/agentry-role-runtime/03-rfc.md ## D6 + ## D8 S1b."
  exit 1
fi

echo "==> park-sleep mock fence (tests/)"
# Ban the manual park pattern: `loop { tokio::time::sleep(...) }` in tests/.
# A bare `loop { sleep(N).await; }` is a park mock — a future that is meant
# never to resolve, implemented as a polling loop. It polls the Tokio timer
# wheel at every sleep interval instead of parking the task permanently.
# The standard library primitive `std::future::pending::<()>().await` parks
# the task exactly once, never wakes, never polls.
#
# User directive (2026-05-25, verbatim): "AGAIN 2 anti-patterns you keep
# repeating: - hardcoded connection strings - poll/wait !!!!" See
# ~/.claude/projects/-var-mnt-workspaces-agentry/memory/
# feedback_test_no_hardcoded_conn_no_poll.md for the binding rule.
#
# cfdb cannot express this pattern: cfdb extracts Item/CallSite nodes from
# src/ only (not integration-test files), and integer literals such as the
# Duration::from_secs argument are not captured. The fence is therefore a
# 3-line shape grep: `loop {` / tokio::time::sleep / `}` (closing brace alone
# on the next line) — a bare park loop with no other body statements.
# Legitimate polling loops (loop + sleep + condition check) have at least one
# non-`}` line after the sleep and are NOT matched.
#
# Pre-existing violation fixed in same PR (#1154 cluster 1a):
#   crates/orchestrator-runtime/tests/groups/captain/captain_accept_resumes_role_chain.rs:246
#   → std::future::pending::<()>().await; unreachable!()
#
# Expected: 0 violations on a clean tree. Any row is a violation.
park_sleep_violations=$(find crates -path '*/tests/*.rs' -print0 2>/dev/null | \
    xargs -0 awk '
        FNR == 1 { state = 0 }
        {
            if (state == 2 && $0 ~ /^[[:space:]]*\}[[:space:]]*$/) {
                print FILENAME ":" loop_line ": park-sleep mock (loop+sleep+})"
                state = 0
            } else if (state == 1 && $0 ~ /tokio::time::sleep/) {
                state = 2
            } else if ($0 ~ /loop \{/) {
                state = 1
                loop_line = FNR
            } else {
                state = 0
            }
        }
    ' 2>/dev/null || true)
if [ -n "$park_sleep_violations" ]; then
    echo "FAIL: park-sleep mock pattern detected in tests/ — use std::future::pending::<()>().await; unreachable!() instead:"
    printf '%s\n' "$park_sleep_violations"
    exit 1
fi

echo "==> bare-sleep fence (tests/)"
# Ban bare tokio::time::sleep / std::thread::sleep calls in tests/*.rs files.
# A bare sleep(N).await in a test is a polling proxy for an asynchronous
# outcome: it waits a fixed duration and hopes the producer finished. The
# correct fix is a producer-side CompletionSignal (see
# specs/concepts/boundary_signaling.md ## CompletionSignal taxonomy).
#
# User directive (2026-05-25, verbatim): "AGAIN 2 anti-patterns you keep
# repeating: - hardcoded connection strings - poll/wait !!!!" See
# ~/.claude/projects/-var-mnt-workspaces-agentry/memory/
# feedback_test_no_hardcoded_conn_no_poll.md for the binding rule.
#
# cfdb cannot express this pattern: cfdb extracts Item/CallSite nodes from
# src/ only (not integration-test files under tests/), so no tests/ sleep
# call ever produces a cfdb violation. The fence is therefore a text-pattern
# awk grep: flag any line where `sleep` or `sleep_until` is followed by `(`
# AND the character before `sleep` is a non-identifier character (covers
# tokio::time::sleep, std::thread::sleep, thread::sleep, and the
# `tokio::time::sleep_until(deadline)` deadline arm of a `select!` poll loop).
# The `(_until)?` arm was added after a `wait_for` poll loop slipped the
# original `sleep(`-only anchor: the loop wrapped an already-synchronous
# result (a value a preceding `.await` had produced) and used `sleep_until`
# for its deadline, so the fence saw no `sleep(` and let it through. Widening
# the anchor closes that gap; `sleep_until` has no legitimate non-poll use in
# a test (a real bounded wait is `tokio::time::timeout`, which is not matched).
# A flagged line is suppressed only when that line OR the immediately
# preceding line contains the text `allow-sleep` (boundary_signaling.md
# INV-boundary_signaling-no-bare-sleep exception (c) annotation).
#
# Expected: 0 violations on a clean tree. Any row is a violation.
bare_sleep_violations=$(find crates -name '*.rs' -path '*/tests/*' -print0 2>/dev/null | \
    xargs -0 awk '
        FNR == 1 { prev = "" }
        {
            if ($0 ~ /(^|[^a-zA-Z0-9_])sleep(_until)?[[:space:]]*\(/) {
                if ($0 !~ /allow-sleep/ && prev !~ /allow-sleep/) {
                    print FILENAME ":" FNR ": bare sleep call in tests/ — use a CompletionSignal instead; see specs/concepts/boundary_signaling.md"
                }
            }
            prev = $0
        }
    ' 2>/dev/null || true)
if [ -n "$bare_sleep_violations" ]; then
    echo "FAIL: bare sleep call(s) detected in tests/ — use a CompletionSignal instead:"
    printf '%s\n' "$bare_sleep_violations"
    exit 1
fi

echo "==> hardcoded-redis-url fence (tests/)"
# Ban hardcoded loopback/RFC1918 Redis URL string literals in tests/*.rs files.
# A test helper that silently defaults to a hardcoded host when the env var is
# unset hides the test's Redis dependency; the correct pattern is `.ok()?` on
# the env::var Result so the helper returns None and the test skips cleanly.
#
# This is a sibling fence to the bare-sleep fence above. cfdb cannot express
# this pattern: cfdb extracts Item/CallSite/Literal nodes from src/ only — the
# extractor's file walk is anchored at src/, so tests/ files produce 0 Literal
# nodes. The deleted arch-ban-hardcoded-redis-url-in-tests.cypher (which
# filtered `l.file =~ '.*/tests/.*'`) always matched 0 rows — a permanently-
# green no-op. This grep fence supersedes it for the tests/ surface.
#
# Scope: lines containing a redis:// URL with loopback (127.0.0.1, localhost)
# or RFC1918 (10.*, 192.168.*) host in any *.rs file whose path contains
# /tests/, excluding comment lines (content starting with //) and
# spawner_test.rs (its Redis URL literals are test inputs to the URL-rewriter
# function under test, not live connection targets; carved out of the EPIC
# #1438 test-clustering — stays a root binary because it mutates the
# process-global AGENTRY_REDIS__URL env var, which would race co-resident
# tests in a merged binary) and arch_check_redis_fence_smoke.rs (its Redis URL
# literal is test input to verify the grep pattern itself, not a live
# connection target; now under groups/specs_topology/, filename unchanged so
# the carve-out still matches). Mirrors the WHERE clause of the deleted cypher.
#
# Expected: 0 violations on a clean tree. Any row is a violation.
hardcoded_redis_violations=$(find crates -name '*.rs' -path '*/tests/*' \
    ! -path '*/spawner_test.rs' \
    ! -path '*/arch_check_redis_fence_smoke.rs' -print0 2>/dev/null | \
    xargs -0 grep -HEn 'redis://([^@"]*@)?(127\.0\.0\.1|localhost|10\.|192\.168\.).*:[0-9]+' \
    2>/dev/null \
    | grep -vE ':[0-9]+:[[:space:]]*//' \
    || true)
if [ -n "$hardcoded_redis_violations" ]; then
    echo "FAIL: hardcoded Redis URL literal in tests/ — use AGENTRY_TEST_REDIS_URL env var and .ok()? to skip cleanly when unset:"
    printf '%s\n' "$hardcoded_redis_violations"
    exit 1
fi

echo "==> test-root-purity fence (clustered test binaries)"
# A depth-1 tests/*.rs root file is a cargo-linked test binary. After the
# test-clustering migration (EPIC #1438) every such root file is a THIN
# AGGREGATOR: it may contain only module declarations (#[path] mod / mod /
# use / attribute / doc-comment lines) — never a #[test] or #[tokio::test]
# function directly. Test functions live in tests/groups/<cluster>/<feature>.rs
# leaves, pulled into the aggregator via #[path]. Only the aggregator links as
# a binary; leaves are invisible to cargo auto-discovery. This makes
# re-fragmentation (one test binary per file — the 10-min-CI cause this EPIC
# removed) structurally impossible: a stray #[test] in a root file fails CI.
# See docs/conventions/test_separation.md ## ClusteredRootLayout.
#
# cfdb cannot host this rule: cfdb extracts src/ only, never tests/ (its file
# walk is anchored at src/). It is a grep fence, like the park-sleep /
# bare-sleep / hardcoded-redis fences above.
#
# Scope (unconditional over crates/ with explicit carve-outs):
#   - The four below-elbow flat crates (orchestrator-infra, validators,
#     quality-fast, trace-query) are NOT clustered by design — their root
#     files legitimately hold #[test] fns; the link-step saving there is
#     below the diminishing-returns elbow. Carved out.
#   - team_validator_test.rs reads include_str!("../../../seed/...") with a
#     path relative to its own location, so it cannot move down a directory
#     level. It stays a root binary by design. Carved out.
#   - Process-global-state mutators stay root binaries: clustering puts
#     formerly-separate test processes into one binary where tests run on
#     parallel threads, so a test that mutates the process CWD or an env var
#     races its co-residents. coder_runner_cwd_guard_test.rs mutates the CWD
#     (assert_workspace_cwd → set_current_dir); ra_query_prepass_test.rs (PATH),
#     fsm_hot_path_detached_smoke.rs (GITEA_TOKEN) and spawner_test.rs
#     (AGENTRY_REDIS__URL) mutate env vars. Each stays isolated as its own
#     binary. Carved out.
#
# Clause 1 — no #[test] / #[tokio::test] / #[tokio::test(...)] declared
# directly in an enforced root file. The regex is anchored at line start
# (after optional whitespace) so an aggregator doc-comment phrase such as
# "no #[test] functions here" — which begins with //! — never matches.
test_root_fn_violations=$(find crates -path '*/tests/*.rs' -not -path '*/tests/*/*' \
    -not -path 'crates/orchestrator-infra/tests/*' \
    -not -path 'crates/validators/tests/*' \
    -not -path 'crates/quality-fast/tests/*' \
    -not -path 'crates/trace-query/tests/*' \
    -not -path 'crates/orchestrator-runtime/tests/team_validator_test.rs' \
    -not -path 'crates/agentry-role-runtime/tests/coder_runner_cwd_guard_test.rs' \
    -not -path 'crates/agentry-role-runtime/tests/ra_query_prepass_test.rs' \
    -not -path 'crates/orchestrator-runtime/tests/fsm_hot_path_detached_smoke.rs' \
    -not -path 'crates/orchestrator-runtime/tests/spawner_test.rs' -print0 2>/dev/null | \
    xargs -0 -r grep -nHE \
      '^[[:space:]]*#\[(test|tokio::test|rstest|test_case|test_log::test|async_std::test)(\]|\()|^[[:space:]]*#\[cfg_attr\(test' \
      2>/dev/null || true)
if [ -n "$test_root_fn_violations" ]; then
    echo "FAIL: #[test]/#[tokio::test] declared directly in a top-level tests/*.rs root file — a root file must be a thin aggregator; move the test into tests/groups/<cluster>/<feature>.rs and declare the leaf via #[path] mod in the aggregator (see docs/conventions/test_separation.md ## ClusteredRootLayout):"
    printf '%s\n' "$test_root_fn_violations"
    exit 1
fi

# Clause 2 — a module name may be declared in MORE THAN ONE of a crate's enforced
# root files ONLY when every declaration resolves to the IDENTICAL #[path] file:
# the sanctioned cross-cluster SharedTestDouble pattern
# (docs/conventions/test_separation.md ### SharedTestDouble). The hazard this
# guards is two aggregators each pulling a DIFFERENT file under the SAME module
# name (type-incompatible copies that drift), so the key is the
# (module name, #[path] target) PAIR — not the bare name. Same name + same file =
# one shared double, allowed; same name + two files = the copy hazard, rejected.
# A `mod` with no preceding #[path] gets a per-root sentinel target, so a bare
# `mod <name>;` recurring across roots is still flagged. The mod regex matches
# `pub mod` / `pub(crate) mod` too, so a visibility prefix cannot evade the check.
# Emits "<crate>\t<modname>\t<target>"; flags any (crate, modname) carrying more
# than one DISTINCT target. Expected: 0 rows on a clean tree.
test_root_dup_mod=$(find crates -path '*/tests/*.rs' -not -path '*/tests/*/*' \
    -not -path 'crates/orchestrator-infra/tests/*' \
    -not -path 'crates/validators/tests/*' \
    -not -path 'crates/quality-fast/tests/*' \
    -not -path 'crates/trace-query/tests/*' \
    -not -path 'crates/orchestrator-runtime/tests/team_validator_test.rs' \
    -not -path 'crates/agentry-role-runtime/tests/coder_runner_cwd_guard_test.rs' \
    -not -path 'crates/agentry-role-runtime/tests/ra_query_prepass_test.rs' \
    -not -path 'crates/orchestrator-runtime/tests/fsm_hot_path_detached_smoke.rs' \
    -not -path 'crates/orchestrator-runtime/tests/spawner_test.rs' 2>/dev/null | \
    while read -r f; do
        crate=${f%/tests/*}
        awk -v crate="$crate" -v file="$f" '
            /^[[:space:]]*#\[[[:space:]]*path[[:space:]]*=/ {
                if (match($0, /"[^"]+"/)) pend = substr($0, RSTART + 1, RLENGTH - 2);
                next
            }
            /^[[:space:]]*(pub[[:space:]]*(\([^)]*\))?[[:space:]]+)?mod[[:space:]]+[A-Za-z_][A-Za-z0-9_]*[[:space:]]*;/ {
                name = $0;
                sub(/^[[:space:]]*(pub[[:space:]]*(\([^)]*\))?[[:space:]]+)?mod[[:space:]]+/, "", name);
                sub(/[[:space:]]*;.*$/, "", name);
                print crate "\t" name "\t" (pend == "" ? "NOPATH:" file ":" name : pend);
                pend = "";
                next
            }
            /^[[:space:]]*#\[/ { next }
            { pend = "" }
        ' "$f"
    done | sort -u | awk -F'\t' '
        { seen[$1 "\t" $2]++ }
        seen[$1 "\t" $2] == 2 { dup[$1 "\t" $2] = 1 }
        END { for (k in dup) print k }' || true)
if [ -n "$test_root_dup_mod" ]; then
    echo "FAIL: a module name is declared across a crate's tests/*.rs root files under MORE THAN ONE #[path] target (type-incompatible-copy hazard). A name shared across clusters MUST resolve to ONE identical #[path] file (docs/conventions/test_separation.md ### SharedTestDouble); differing files under one name are forbidden:"
    printf '%s\n' "$test_root_dup_mod"
    exit 1
fi

echo "==> require-tracing fence (lifecycle_redis)"
# The projector write path MUST emit structured logs on the success branch
# and the Backend-error (transient) branch so operators can distinguish
# advancement from a stuck retry loop. Both message strings were introduced
# by the observability PR (part of #1152) and are pinned here so a future
# deletion of either tracing call fails the fence immediately.
# A count-only fence can be silently bypassed by accruing unrelated tracing
# calls; these greps pin the exact message strings instead.
LIFECYCLE_REDIS_RS="crates/orchestrator-runtime/src/lifecycle_redis.rs"
if ! grep -q 'projector write committed' "$LIFECYCLE_REDIS_RS"; then
    echo "FAIL: $LIFECYCLE_REDIS_RS is missing the success-branch tracing::debug! message 'projector write committed'"
    echo "The projector write path MUST emit a structured debug log on success — see issue #1152."
    exit 1
fi
if ! grep -q 'projector write failed at EVALSHA' "$LIFECYCLE_REDIS_RS"; then
    echo "FAIL: $LIFECYCLE_REDIS_RS is missing the Backend-error-branch tracing::warn! message 'projector write failed at EVALSHA'"
    echo "The projector write path MUST emit a structured warn log on transient failure — see issue #1152."
    exit 1
fi

echo "==> require-dispatch-latency fence (brief_execution_driver handle_brief)"
# The four canonical dispatch-latency call sites in handle_brief's outer loop
# MUST all be present. A minimum of 4 occurrences of the literal
# `dispatch_latency::record_step` in brief_execution_driver.rs is required (one per site:
# compute_ready, partition_by_precondition, messages_by_role_from_trace,
# prepare_runs). The grep counts every occurrence including comments and
# string literals; if a future PR comments out a call site the cypher rule
# (a follow-up brief) will catch true removal via cfdb :Call edges. This
# grep is the structural minimum for this slice.
# Inspiration: require-tracing fence pattern from brief 1152b.
dispatch_latency_count=$(grep -c 'dispatch_latency::record_step' "$BRIEF_EXEC_RS" || true)
if [ "${dispatch_latency_count:-0}" -lt 4 ]; then
    echo "FAIL: $BRIEF_EXEC_RS has fewer than 4 occurrences of dispatch_latency::record_step (found: ${dispatch_latency_count:-0})"
    echo "The four canonical handle_brief outer-loop call sites (compute_ready, partition_by_precondition, messages_by_role_from_trace, prepare_runs) must each call dispatch_latency::record_step — see specs/concepts/dispatch_latency.md #### Required call sites."
    exit 1
fi

echo "==> await-ok statement-level silence fence (orchestrator-runtime, agentry-role-runtime src/)"
# Ban the statement-level `.await.ok();` pattern in production source.
# Distinguish from `.await.ok()?` (Option-propagation, doctrine-allowed):
# the semicolon terminator marks the silent-swallow shape. cfdb cannot
# express "statement terminator vs ? operator" via :Use predicates, so
# this is a text-pattern grep here, consistent with the park-sleep,
# require-tracing, and require-dispatch-latency fences above.
#
# User-binding doctrine: CLAUDE.md ## §1 + feedback_no_tech_debt_for_speed.md
# — every tech-debt fix MUST add a code-level fence against re-introduction.
# The OBS half of #1149 fixed the cited DOL + audit-append sites; this
# fence prevents regression.
#
# Expected: 0 violations on a clean tree. Any row is a violation.
await_ok_silence=$(grep -rnE '\.await\.ok\(\);' \
    crates/orchestrator-runtime/src/ \
    crates/agentry-role-runtime/src/ \
    2>/dev/null || true)
if [ -n "$await_ok_silence" ]; then
    echo "FAIL: statement-level .await.ok(); silent swallow in production source — replace with 'if let Err(e) = ... { tracing::warn!/debug!(...) }':"
    printf '%s\n' "$await_ok_silence"
    exit 1
fi

echo "==> no-eprintln-in-lib fence (orchestrator-runtime, agentry-role-runtime src/)"
# Ban eprintln! in library code of the two crates whose code runs inside a
# spawned process whose stdout IS the trace wire. eprintln! writes to stderr —
# outside the agent's stdout wire format — so the orchestrator never parses it
# as a typed Event and the line never lands on the brief trace stream the
# Captain queries (INV-agent_contract-typed-event-stream,
# specs/concepts/agent_contract.md: "an agent's stdout is the wire format ...
# the orchestrator never silently drops a line"). Library diagnostics MUST
# route through agentry_role_runtime::trace::emit_event (role-runner side) or
# the RedisTraceWriter path (orchestrator-runtime side).
#
# This MUST be a grep, not a cfdb cypher rule: cfdb extracts CallSite nodes
# for method/function calls only, NOT macro invocations — the extractor's
# walk_macro_tokens recurses into a macro's token stream but never emits a
# CallSite for the macro name, so `cs.callee_path = 'eprintln'` matches zero
# rows. The prior arch-ban-stdio-in-lib.cypher relied on that predicate and was
# therefore a silent no-op (it never fired regardless of scope); it is removed
# in this PR and replaced by this grep, consistent with the await-ok-silence
# and park-sleep fences above.
#
# Allowlist: bin/ entry points + cli_*.rs shims (print to stdout/stderr by
# design) — the same structural carve-out the cypher rule had. NO named-file
# exclusions: any eprintln! a lib module would need on a non-trace CLI path
# (e.g. a --version handler) must instead be an infallible path or live in
# bin/, per CLAUDE.md ## Methodology (no allowlist; fix violations in-PR).
#
# User-binding doctrine: feedback_no_tech_debt_for_speed.md — every tech-debt
# fix MUST add a code-level fence against re-introduction. This fence backs the
# post_mortem_clusterer eprintln->emit_event fix shipped in the same PR.
#
# Comment-line exclusion: the fence bans eprintln! *in code*, so a line whose
# source content begins with a comment marker (//, ///, //!) is excluded — a
# doc comment that *mentions* the macro to document this very fence (e.g.
# "never `eprintln!`") is not a *use* of it, and commented-out code is not a
# live diagnostic. Without this, the fence false-positives on its own prose:
# workspace.rs (#1358) documents "never eprintln!" and collided with this
# fence on develop (merge-skew between two independently-green PRs). The grep
# -rn output is `file:line:content`; the second -vE drops rows whose content
# starts with optional whitespace then `//`. Real eprintln! code never starts
# a line with `//`, so it is never excluded.
#
# Expected: 0 violations on a clean tree. Any row is a violation.
eprintln_in_lib=$(grep -rnE '\beprintln!' \
    crates/orchestrator-runtime/src/ \
    crates/agentry-role-runtime/src/ \
    2>/dev/null \
    | grep -vE '/bin/|/cli_[^/]*\.rs' \
    | grep -vE '^[^:]+:[0-9]+:[[:space:]]*//' \
    || true)
if [ -n "$eprintln_in_lib" ]; then
    echo "FAIL: eprintln! in library source — route diagnostics through trace::emit_event (role-runner) or RedisTraceWriter (orchestrator-runtime):"
    printf '%s\n' "$eprintln_in_lib"
    exit 1
fi

echo "==> INV-mission-provenance fence (mission_frame_dispatch stamps issue_number join key)"
# Per INV-mission-provenance (specs/concepts/mission.md #### Operational invariants):
# A mission-loop DISPATCH MUST stamp the brief with the selected objective's
# issue_number — the join key the objective->brief->premise lineage resolves on.
# An objective whose dispatched briefs cannot be recovered by the join is an
# untraceable advance.
#
# This fence verifies that mission_frame_dispatch.rs contains the "issue_number"
# string literal as a JSON key in the compose_mission_advance_brief function's
# payload construction. The comment inside the compose function explicitly
# documents this as the INV-mission-provenance join key. Any removal of this key
# from the payload breaks the lineage and violates the invariant.
#
# Text-pattern grep: cfdb cannot verify payload field names from serde_json::json!
# macro invocations (the extractor does not expand macro token streams into
# structured payload keys). This is consistent with the require-tracing,
# dispatch-latency, await-ok, and no-eprintln fences above — all text-pattern
# greps where cfdb predicate resolution is insufficient.
#
# Expected: at least one match. Zero matches means the join key is absent.
MISSION_FRAME_DISPATCH="crates/agentry-role-runtime/src/mission_frame_dispatch.rs"
if [ ! -f "$MISSION_FRAME_DISPATCH" ]; then
    echo "FAIL: $MISSION_FRAME_DISPATCH does not exist — INV-mission-provenance dispatch path is missing"
    exit 1
fi
mission_provenance_count=$(grep -c '"issue_number"' "$MISSION_FRAME_DISPATCH" || true)
if [ "${mission_provenance_count:-0}" -lt 1 ]; then
    echo "FAIL: $MISSION_FRAME_DISPATCH does not stamp \"issue_number\" in the brief payload"
    echo "INV-mission-provenance (specs/concepts/mission.md #### Operational invariants) requires"
    echo "the mission-advance brief to carry issue_number as the provenance join key."
    exit 1
fi

echo "==> no-code-fences-in-specs fence (specs/concepts/)"
# Specs carry contracts as PROSE WITH TITLES, never as code. A ```rust (or any
# programming-language) fence in a concept doc pins an implementation — the
# spec owner coding through the coder — which collapses the spec-ownership ↔
# code-ownership tension. The trait/port contract lives in prose under its `##`
# heading; the coder owns the signature. graph-specs enforces concept-level
# equivalence only (signature-equivalence is retired — specs/dialect.md).
#
# This is a grep fence: fence presence in the markdown spec layer is not a
# cfdb/graph-specs surface. It bans programming-language fence openers in
# specs/concepts/*.md. Non-code fences are design illustrations and ALLOWED:
# ```text (ASCII diagrams), ```json / ```yaml / ```toml (data/format examples),
# ```markdown / ```mermaid. The denylist below is the set of real programming
# languages. Drafts (specs/drafts/) are gate-ignored staging and convert on
# promotion, so they are out of scope here (the enforced layer is concepts/).
#
# User-binding doctrine: CLAUDE.md ## Captain role — spec owner ### Specs carry
# intent as prose, never code.
#
# Expected: 0 violations on a clean tree. Any row is a violation.
spec_code_fences=$(grep -rnE '^[[:space:]]*```(rust|rs|sh|bash|shell|zsh|console|python|py|javascript|js|typescript|ts|tsx|jsx|go|golang|java|kotlin|kt|c|cpp|c\+\+|cxx|cc|hpp|csharp|cs|ruby|rb|php|swift|scala|perl|lua|dart|haskell|hs|elixir|erlang|clojure|ocaml|nim|zig)[[:space:]]*$' \
    specs/concepts/ 2>/dev/null || true)
if [ -n "$spec_code_fences" ]; then
    echo "FAIL: programming-language code fence(s) in specs/concepts/ — specs carry contracts as prose with titles, not code (the coder owns the signature). Re-express the contract as prose under its ## heading. See CLAUDE.md ## Captain role — spec owner ### Specs carry intent as prose, never code + specs/dialect.md:"
    printf '%s\n' "$spec_code_fences"
    exit 1
fi

# Content-sniff (closes the ```text-laundering hole — the fsm_merge_rail scar
# surfaced by the corpus bias-hunt): a signature hidden inside a NON-code-tagged
# fence (```text, or an untagged ```) evades the opener denylist above, which
# keys on the language TAG only. Sniff inside every fenced block for Rust-
# signature tokens that cannot appear in a legitimate ASCII diagram (state
# transitions `A -> B`) or a data/format example: a `fn name(` definition, a
# `pub trait|struct|enum|fn` item, or a typed return arrow (`-> Result|Option|
# anyhow::|...`). Content over tag. Expected: 0 violations on a clean tree.
spec_laundered_sigs=$(awk '
    FNR==1 { infence=0 }
    /^[[:space:]]*```/ { infence = !infence; next }
    infence &&
    ( $0 ~ /(^|[[:space:]])(pub[[:space:]]+)?(async[[:space:]]+)?fn[[:space:]]+[A-Za-z_][A-Za-z0-9_]*[[:space:]]*\(/ ||
      $0 ~ /^[[:space:]]*pub[[:space:]]+(trait|struct|enum|fn|async[[:space:]]+fn)[[:space:]]/ ||
      $0 ~ /->[[:space:]]*(Result|Option|Vec|Arc|Box|anyhow::|impl[[:space:]])/ ) { print FILENAME ":" FNR ": " $0 }
' $(find specs/concepts -name '*.md') 2>/dev/null || true)
if [ -n "$spec_laundered_sigs" ]; then
    echo "FAIL: a programming-language signature laundered inside a non-code fence (e.g. a text-tagged fence) in specs/concepts/ — the fence tag is allowed but the body is a pinned signature. Re-express the contract as prose under its ## heading (name the method by role + what it returns; never carry the param list, the return arrow, or an API type). See CLAUDE.md ## Captain role — spec owner ### Specs carry intent as prose, never code:"
    printf '%s\n' "$spec_laundered_sigs"
    exit 1
fi

echo "==> provisioning dependency-direction fence (provisioning* Cargo.toml)"
# RFC-provisioning §3.2 / §11.4 + specs/concepts/provisioning.md HARD CONSTRAINT:
# the provisioning* crates are a hexagonal cut whose load-bearing invariant is the
# dependency DIRECTION — daemon → provisioning, NEVER the reverse. A provisioning*
# crate (provisioning-model today; provisioning + provisioning-podman in Phase 1)
# MUST NOT depend on the daemon crates: orchestrator-runtime, orchestrator-observe,
# orchestrator-fsm, orchestrator-memory, agentry-role-runtime. orchestrator-types
# (the shared-kernel leaf) is the one legal workspace dependency.
#
# This is a CARGO-level invariant: a crate cannot use another crate's types
# without declaring the dependency. cfdb models code SYMBOLS (Item/CallSite/
# Literal), NOT Cargo dependency edges, so a cypher rule cannot express
# crate-A-↛-crate-B completely (it would miss type-only uses). This grep over
# provisioning*/Cargo.toml is the complete, structural fence — consistent with the
# other arch-check greps where cfdb's model is insufficient. It scans every
# dependency form: `name = …`, `name.workspace = …`, and `[*-dependencies.name]`
# sub-tables (covering [dependencies] / [dev-dependencies] / [build-dependencies]).
#
# INV-provisioning-no-runtime-dep (specs/concepts/provisioning.md). Structural;
# retire-when: never. Expected: 0 violations on a clean tree.
prov_dep_violations=$(find crates -maxdepth 2 -path 'crates/provisioning*/Cargo.toml' -print0 2>/dev/null | \
    xargs -0 -r grep -HnE '^[[:space:]]*(orchestrator-runtime|orchestrator-observe|orchestrator-fsm|orchestrator-memory|agentry-role-runtime)[[:space:]]*[=.]|^\[[a-z-]*dependencies\.(orchestrator-runtime|orchestrator-observe|orchestrator-fsm|orchestrator-memory|agentry-role-runtime)\]' \
    2>/dev/null || true)
if [ -n "$prov_dep_violations" ]; then
    echo "FAIL: a provisioning* crate declares a forbidden daemon-crate dependency. provisioning* MUST NOT depend on orchestrator-runtime/-observe/-fsm/-memory/-role-runtime (arrow up only: daemon → provisioning); orchestrator-types is the one legal workspace dep. See specs/concepts/provisioning.md (HARD CONSTRAINT / INV-provisioning-no-runtime-dep) + RFC-provisioning-bounded-context.md §3.2:"
    printf '%s\n' "$prov_dep_violations"
    exit 1
fi

echo "==> ContainerSpec construction-monopoly fence (provisioning-model lib.rs)"
# INV-provisioning-renderer-substitutes-not-infers (specs/concepts/provisioning.md
# ## ContainerSpec). ContainerSpec is constructible ONLY through its sole
# `from_declared` constructor — its fields are PRIVATE, exactly the Digest
# precedent in the same leaf (private fields + sole validating constructor +
# hand-serde). A `pub` field on ContainerSpec would re-open field-by-field
# construction and let the renderer fabricate (infer) a container instead of
# substituting a declared one, collapsing the type-level half of the fence.
#
# The compiler visibility fence is PRIMARY and sufficient (RFC §11.2): private
# fields make external struct-literal construction a compile error. This grep is
# the best-effort companion tripwire that catches the monopoly being weakened in
# review — the established agentry pattern for a boundary cfdb cannot express
# (cfdb's :CallSite carries no receiver-type qualification, so a ban on
# `::from_declared`/`::new` would catch every `::new` in the workspace; the same
# :Use-model gap arch-ban-connectionmanager-in-ports documents). It is the
# sibling of the lifecycle-ports ConnectionManager grep above.
#
# Mechanic: extract the `pub struct ContainerSpec { … }` field block (from the
# struct opener to the first line that is a lone closing brace) and fail if any
# field line declares `pub`. A non-fragile shape match — ContainerSpec is a
# top-level item with a unique name and a single brace-delimited block; doc
# comments and attributes never contain a bare `pub ` field token.
PROV_MODEL_LIB="crates/provisioning-model/src/lib.rs"
container_spec_pub_field=$(awk '
    /^pub struct ContainerSpec \{/ { inblock = 1; next }
    inblock && /^\}/ { inblock = 0 }
    inblock && /^[[:space:]]*pub[[:space:]]/ { print FNR ": " $0 }
' "$PROV_MODEL_LIB" || true)
if [ -n "$container_spec_pub_field" ]; then
    echo "FAIL: ContainerSpec declares a pub field in $PROV_MODEL_LIB:"
    printf '%s\n' "$container_spec_pub_field"
    echo "ContainerSpec MUST stay constructible ONLY through its sole from_declared constructor (private fields, the Digest precedent) — a pub field re-opens field-by-field construction and breaks INV-provisioning-renderer-substitutes-not-infers. See specs/concepts/provisioning.md ## ContainerSpec + RFC-declarative-workloads §11.2."
    exit 1
fi
# And the sole constructor itself must survive — its deletion would mean nothing
# can build a ContainerSpec at all (the wire path routes through it).
if ! grep -qE '^[[:space:]]*pub fn from_declared\b' "$PROV_MODEL_LIB"; then
    echo "FAIL: $PROV_MODEL_LIB is missing the sole ContainerSpec constructor 'pub fn from_declared':"
    echo "ContainerSpec is constructible ONLY through from_declared (the Digest precedent) — see specs/concepts/provisioning.md ## ContainerSpec."
    exit 1
fi

echo "==> arch check passed"
