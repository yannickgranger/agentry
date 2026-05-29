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
`env!("CARGO_PKG_VERSION")`. `built_at` is the **committer timestamp of
the embedded `sha`** (`git show -s --format=%ct <sha>`, rendered ISO-8601
UTC), NOT the wall-clock time the binary happened to compile. This is
load-bearing for compilation caching: a given SHA must produce a
byte-identical binary so sccache hits across fresh worktrees, ephemeral
runner containers, and CI re-runs of the same commit. A wall-clock
`built_at` would change on every build and, because `orchestrator-types`
is the foundational leaf crate, cascade a cache miss through every
dependent — all while carrying no decision value, since the Slice C
fence below compares `sha` and never `built_at`. `built_at` is therefore
operator-facing provenance only (the daemon startup log line); its sole
contract is non-emptiness. The `build.rs` that embeds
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

**Dispatcher refusal predicate (Slice C of EPIC #635).** The daemon's `PodmanSpawner` runs a pre-spawn check before launching any role-runner container. It reads the marker at `MARKER_KEY` (daemon's embedded SHA) and execs the role-runner binary's `--version` flag (per-runner embedded SHA, written by Slice B). On mismatch, the spawn is refused with `Reason::ContainerSHAStaleness { daemon_sha, runner_sha }` on the brief's :state. Operator action is to rebuild the runner binary via `just <name>-runner-binary` so the container ships with the matching SHA. The fence degrades gracefully — missing marker, missing binary, unparseable JSON, or subprocess failure all skip the check with a WARN log, the spawn proceeds. The fence enforces freshness when it CAN.

### RunnerBuildProvenance

The runner side carries the same shape under a distinct type so the
two bounded contexts (daemon identity vs runner-fleet identity) stay
separate. `agentry_role_runtime::build_provenance::RunnerBuildProvenance`
is the per-runner record, populated by the same compile-time triple
(`option_env!("AGENTRY_GIT_SHA")`, `option_env!("AGENTRY_BUILD_TS")`,
`env!("CARGO_PKG_VERSION")`). Each crate that embeds its own SHA needs
its own `build.rs` + `option_env!` pair: the
`agentry-role-runtime/build.rs` is co-located with
`agentry-role-runtime/src/build_provenance.rs` for the same load-bearing
reason as the orchestrator-types pair. The runner exposes its record
via the `agentry_role_runtime::build_provenance::handle_version_flag`
helper, which Slice C's spawner pre-check calls by execing
`<runner-binary> --version` and parsing the single-line JSON it prints
on stdout; a mismatch against the daemon's marker SHA refuses the
spawn. `RunnerBuildProvenance` is deliberately not the same type as
`BuildProvenance` (above) — collapsing them into one cross-crate type
would lose the bounded-context boundary and force the daemon and the
14 runner binaries to share a build script, which the cross-crate
`cargo:rustc-env=` scoping rule forbids.

#### Operational invariants

- INV-build_provenance-cardinality-one-atomic-set: **The daemon writes a cardinality-1 `BuildProvenance` record to `agentry:daemon:build_provenance` via an atomic Redis `SET` immediately after the connection is established and BEFORE `daemon::run` enters its brief-intake loop.** Per ## BuildProvenance: nothing else writes the key; each newly-started daemon overwrites it with its own values, so daemon swaps preserve the cardinality-1 invariant without coordination.
  [enforced-by: prose-only — single SET site in `crates/orchestrator-runtime/src/daemon.rs` (immediately post-connection); behavioural coverage in daemon-startup integration tests; retire-when: arch-ban-build-provenance-write-outside-daemon-startup — when a cypher rule can detect any non-startup site writing the key, promote]

- INV-build_provenance-daemon-startup-abort-on-failure: **If the marker write fails, the daemon aborts startup via `?` propagation; a successful daemon-up implies a successful marker.** Per ## BuildProvenance: the atomic SET uses `?` propagation, not best-effort.
  [enforced-by: prose-only — `?`-propagation at the marker-write call site; behavioural coverage in daemon-startup-with-redis-down tests; retire-when: never — abort-on-failure is doctrine, not transitional]
