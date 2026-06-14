# Validation

The bounded context that owns *deterministic gates run against a candidate
diff before the daemon accepts a brief*. Distinct from `review` —
`ReviewFinding` is the structured record of *any* gate (mechanical or
model); `Validation` is the pipeline of mechanical gates wired per
`ValidatorPipeline` and run by the ship tool.

Brief 2 of EPIC #152 introduces the type-level scaffolding only. Stub
implementations return a passing report; brief 3 ports the existing
reviewer-mechanical logic into real `Validator` impls; brief 4 wires the
ship binary to dispatch via `validators::registry_for(pipeline)`, where
the `ValidatorPipeline` is derived from the brief's `TaskShape`.

## Validator

The trait every gate implements. Object-safe, async, fallible. Each impl
declares a stable `name()` (used in dashboards and reports) and a `run()`
that consumes a `BriefCtx` and returns a `ValidatorReport`. The trait is
intentionally agnostic of run mechanism — implementations may shell out
to cargo, hit a container, walk the diff in-process, or call a remote
service. The pipeline holds `&'static dyn Validator`s — every concrete
implementation is a unit-struct singleton, addressable by static
reference.

The trait carries two methods:

- **`name`** — returns the validator's stable identifier (used in dashboards
  and reports). The same string for the lifetime of the implementation.
- **`run`** — async and fallible; consumes a `BriefCtx` (the per-brief
  execution context) and produces a `ValidatorReport` recording pass/fail plus
  any findings. An `Err` signals the gate could not be evaluated (infra
  failure), distinct from a `ValidatorReport` that ran and reported failures.

## BriefCtx

The per-brief execution context handed to every validator: the workspace
path to inspect, the brief id (for log + report attribution), and the
list of files changed by the coder vs the base branch. The ship tool
populates `changed_files` from `git diff --name-only`; stubs and tests
leave it empty.

## ValidatorReport

The record a validator produces. Names the validator that produced it,
records pass/fail, and carries zero or more `ValidatorFinding`s. Pass
means no findings worth surfacing; fail means at least one blocker. The
ship tool (`crates/coder-precommit/src/bin/ship.rs`) runs the pipeline,
aggregates the per-validator reports, and emits a single pass/fail JSON
report (`{"ok": all_passed, ...}`) before exiting — the daemon does not
consume a `ValidatorReport`. Constructors `pass(name)` and
`fail(name, findings)` keep the happy path concise.

## ValidatorFinding

A single observation produced by a `Validator` — the validators crate's
own structured finding. Fields: `file` (`Option<String>`), `line`
(`Option<u32>`), `severity`, and `message`. The consequence axis reuses
`review::Severity` (validators only ever constructs `Blocker`); the
validators crate owns no `Severity` of its own. Distinct from
`review::ReviewFinding` and the ac-verifier `Finding` — it carries only
the four fields above (no `origin` / `category` / `suggested_fix`), and
its serialized shape is the on-wire form the ship tool emits.

## FmtCheck

The `cargo fmt --check` gate. Runs in the brief's per-brief
`CARGO_TARGET_DIR` so it doesn't clobber the coder's `target/`. Pass on
exit 0; on non-zero exit emits a single Blocker `ValidatorFinding` whose
message is the 2 KiB tail of stderr followed by the 2 KiB tail of stdout
(matching the reviewer-mechanical bash script's combined-output cap).

## ClippyWorkspace

The full-workspace clippy gate: `cargo clippy --workspace --all-targets
-- -D warnings`. Same single-Blocker shape as `FmtCheck` on failure.
Used by pipelines for brief kinds whose blast radius is the whole
workspace (`Refactor`, `Feature`, `Substrate`).

## ClippyScoped

The diff-scoped clippy gate. Walks each path in `BriefCtx::changed_files`
up the directory tree until it hits a `Cargo.toml` containing
`[package]`, collects the unique crate names, and runs `cargo clippy -p
<crate>` per crate. Aggregates one `ValidatorFinding` per failed crate. Falls
back to the workspace-wide invocation when `changed_files` is empty
(e.g. before brief 4 populates it). Used by `ValidatorPipeline::Mechanical`,
where lint scope should match the diff.

## TestWorkspace

The `cargo test --workspace` gate. Same per-brief target dir + single-
Blocker-on-failure shape as `FmtCheck`.

## ArchCheck

The `bash scripts/arch-check.sh` gate — agentry's spec-equivalence and
cfdb-ban-rule pipeline. The script is agentry-specific, so the
validator no-ops with a passing report (no findings) when the script is
absent: the same ship binary runs validators in projects that don't use
arch-check.

## DeadPubCheck

The pre-commit dead-pub gate, implemented as a `Validator` but not yet
wired into any pipeline: no `registry_for` arm references it, so it is
defined-but-dormant rather than an active gate. When run it pipes
`{diff, workspace_root}` JSON to the bind-mounted
`/usr/local/bin/dead-pub-check` binary (whose protocol is documented in
`crates/coder-precommit/src/bin/dead_pub_check.rs`). Falls through with
a passing report and a `debug!` log when the binary isn't present —
mirrors the `dead_pub_check_unavailable` warn-skip in the existing
reviewer-mechanical seed script.

#### Ship binary

The `ship` binary (`crates/coder-precommit/src/bin/ship.rs`) is the
execution entry-point for the `ValidatorPipeline` — the runnable
process that turns the pipeline concept defined above into actual
validator invocations against a candidate diff. `ship` carries no
pub-type surface of its own (it is a binary with a private `main`,
private `Args`, and a private `changed_files` helper); the contract
the rest of the system observes is its environment-variable read
shape, its concurrency shape, and its stdout JSON envelope. The
sub-sections below specify those three contracts.

#### Ship environment-variable contract

`ship` reads exactly three environment variables at startup, all from
the `AGENTRY_*` configuration bucket owned by `configuration.md`:

- `AGENTRY_BRIEF_ID` — required. Hard-fails with the diagnostic
  `"AGENTRY_BRIEF_ID not set; ship must be invoked from a coder
  container"` when absent, since the brief id is load-bearing for
  report attribution and per-brief target-dir isolation. There is no
  default and no degrade-open: a ship invocation outside a coder
  container is a wiring bug, not a runnable mode.
- `AGENTRY_BRIEF_KIND` — optional. Parsed as a `TaskShape` JSON
  string; unrecognised or absent values fall back to
  `TaskShape::Feature`, so a missing kind never blocks publication
  but routes the diff through the full feature pipeline rather than a
  narrower one.
- `AGENTRY_BASE_BRANCH` — optional. Defaults to `"develop"` when
  unset. Used only as the base-ref for `git diff --name-only
  origin/<base>...HEAD` when populating `BriefCtx::changed_files`.

The triple is injected by the orchestrator when it spawns the coder
container; the env-var names are part of the published wiring
contract between the daemon and the ship binary and must not drift.

#### Ship parallel execution

`ship` dispatches the `Validator`s returned by
`validators::registry_for(pipeline)` concurrently via a
`tokio::task::JoinSet`. Every validator runs in its own task; the
binary awaits `join_next()` in a loop until every spawned task has
yielded. There is no inter-validator ordering, no early abort on the
first failure, and no per-validator timeout at this layer — each
`Validator` is responsible for bounding its own runtime, and the
pipeline runs to completion so the operator sees the full set of
findings in a single report rather than a truncated one.

A task that returns `Err` is captured as a synthetic
`ValidatorReport::fail("<dispatch>", vec![])` with the error message
attached; a task that panics is captured as
`ValidatorReport::fail("<panic>", vec![])`. Both shapes propagate
through the same aggregation path as a normal failing report, so a
crashing validator surfaces as a pipeline failure rather than a
silent skip.

#### Ship output envelope

`ship` writes exactly one line to stdout — a serialised JSON object
with five fields:

- `ok` (bool) — `true` iff every collected `ValidatorReport.passed`
  is `true`. The single roll-up bit the daemon and operator gate on.
- `brief_id` (string) — echoed from `AGENTRY_BRIEF_ID`.
- `kind` (TaskShape) — echoed from `AGENTRY_BRIEF_KIND` (or the
  `Feature` default when absent).
- `pipeline` (ValidatorPipeline) — the pipeline derived from `kind`
  via `From<TaskShape>`.
- `validators` (array of ValidatorReport) — the per-validator
  reports, sorted by `validator_name` ASCII order before
  serialisation.

The sort-by-name pass turns the inherently non-deterministic
`JoinSet` completion order into a stable, diffable artifact: re-runs
of the same diff produce byte-identical reports modulo the underlying
validator output, which is the property log scrapers and the
operator's eyeball both depend on. The aggregation is the only
post-collection transform — `ship` does not filter, deduplicate, or
re-classify findings.

Workflow validation is a separate pipeline that runs against
`TeamTopology` records, not against a coder's diff. Six checks compose
the union: vocabulary integrity (parse-time, structurally enforced by
`#[serde(deny_unknown_fields)]` on the workflow types — typos and
unknown keys are rejected before any runtime check sees the topology),
type integrity (non-zero version, non-empty name / roles / terminal),
reference integrity (every `roles[]` entry resolves in the role
registry, every `message_graph` endpoint is in `roles[]`, the
`terminal_role` is in `roles[]`), topological integrity (at least one
entry role, the terminal is reachable from some entry, no orphans),
acyclicity, and single-terminal (exactly one role with no outbound
edges, equal to the declared `terminal_role`). The validator collects
across all checks without short-circuit — see `team_validator.rs`.
Workflow validation runs at two trigger points: register-time (the
`orchestrator team register` CLI runs it before persisting and rejects
the body on any violation) AND dispatch-time (the daemon's
`handle_brief` runs it between `fetch_team` and the role spawn loop, so
a stale or malformed catalog entry is caught with a structured
`team_validation_failed` trace event before any container fires).

#### Operational invariants

- INV-validation-validator-singleton: **Every concrete `Validator` implementation is a unit-struct singleton, addressable by static reference.** Per ## Validator: the pipeline holds `&'static dyn Validator`s. No per-call instantiation; no `Box<dyn Validator>` in the pipeline; no validator carries instance state.
  [enforced-by: prose-only — every `impl Validator for FooCheck { ... }` in `crates/validators/src/impls/` is on a unit struct; `pub const FOO_CHECK: FooCheck = FooCheck;`; behavioural coverage in validator-registry tests; retire-when: arch-ban-validator-with-instance-state — when a cypher rule can detect a `pub struct Foo { ... }` that implements `Validator` and carries fields, promote]

- INV-validation-runs-in-ship-not-daemon: **Validators run in the ship tool, not in the daemon.** Per H1: brief 4 wires the ship binary to dispatch via `validators::registry_for(pipeline)`. The daemon does NOT invoke validators; it consumes the ship tool's emitted JSON envelope (## ValidatorReport) via the standard role-output channel.
  [enforced-by: prose-only — `validators::registry_for` is called only from the ship binary (`crates/coder-precommit/src/bin/ship.rs` or sibling); behavioural coverage in ship integration tests; retire-when: arch-ban-validators-registry-for-outside-ship — when a cypher rule can detect `validators::registry_for` calls outside the ship crate, promote]
