# Build provenance

The bounded context that owns *the daemon's self-description of which
build it is*. EPIC #635 needs a way for downstream slices (notably the
dispatcher refusal in Slice C) to compare the daemon's compiled git SHA
against the SHA a runner expects to find, so that an unswapped daemon
silently serving a freshly-merged brief is caught at dispatch rather
than by the user noticing the wrong behavior in production. The marker
is the on-the-wire form of that self-description.

## BuildProvenance

A cardinality-1 typed record (`sha`, `built_at`, `version`) the daemon
writes to the Redis key `agentry:daemon:build_provenance` immediately
after the redis connection is established and BEFORE `daemon::run`
enters its brief-intake loop. The write is an atomic Redis `SET` with
`?` propagation: if the marker write fails the daemon aborts startup,
so a successful daemon-up implies a successful marker. The marker
survives daemon swaps because each newly-started daemon overwrites it
with its own values; nothing else writes the key.

The three fields are populated at compile time. `sha` and `built_at`
come from `option_env!("AGENTRY_GIT_SHA")` and
`option_env!("AGENTRY_BUILD_TS")`, with literal `"unknown"` fallbacks
when the env vars are absent. `version` comes from the always-present
`env!("CARGO_PKG_VERSION")`. The `build.rs` that embeds
AGENTRY_GIT_SHA / AGENTRY_BUILD_TS lives in orchestrator-types
alongside the `option_env!()` invocation; this co-location is
load-bearing because `cargo:rustc-env=` directives scope to the build
script's own crate. Splitting the build script and the `option_env!()`
call across crates silently degrades both fields to `"unknown"` without
a compile error.

Slice C consumes the marker by reading `MARKER_KEY` at dispatch time
and comparing `sha` against the SHA the runner was launched with;
mismatch is a refusal. The `MARKER_KEY` const in
`orchestrator-types::build_provenance` is the single source of truth
for the key string; daemon write site and dispatcher read site both
import it, so the namespace cannot drift.
