# Discovery: daemon.rs marker-struct promotion (successor to RFC-orchestrator-runtime-cleavage)

**Authored:** 2026-05-26 by Captain session. Facts only, present tense, per
`CLAUDE.md ## Task Framing Protocol ### Step 0`. No prescriptions, no
"should", no "needs". Inputs to a successor RFC that the operator may
choose to dispatch via the same protocol that ratified
`RFC-orchestrator-runtime-cleavage.md` (v4 + post-review + post-review-
post-review, council 4/4).

**Sources:**
- `cfdb extract` on develop tip 60bc183 (2026-05-26, 24 407 nodes / 23 381 edges)
- `docs/rfc/RFC-orchestrator-runtime-cleavage.md` (ratified, all 9 steps landed)
- `specs/concepts/orchestration.md` (11 H2s, ratified 2026-05-24)
- Source files under `crates/orchestrator-runtime/src/`

## Scope

This discovery maps the current state of `crates/orchestrator-runtime/src/daemon.rs` after
RFC-orchestrator-runtime-cleavage v4 landed in full (commits `cafb55d`
through `cb5dff2`, `a77dd82`, `45e5958`, `36a2d4a` plus post-review
revisions `0edd41b`, `7dd1c63`, `4f7097d`, `be6ec35`). It exists because
cleavage v4 explicitly carved its own scope to exclude the marker-struct
promotion: `BriefSequencer` and `BriefExecutionDriver` land as zero-method
marker types pointing at `pub async fn run` and `pub async fn handle_brief`
bodies. The marker doc-comments name a future PR as the body-relocation
owner; that PR is not yet in flight.

## daemon.rs current state (develop tip 60bc183)

- LOC: 3092
- Production fns: 40
- Test fns: 81 (lines 933-onward, `mod tests`)
- Structs: 8
- Enums: 2
- Consts: 4
- Module-level doc-comment: lines 1-9 (3-sentence summary of XREAD intake + per-brief DAG walk + rework rewind)

## Production fns by line

cfdb item rows for `kind="fn"` AND `file =~ ".*orchestrator-runtime/src/daemon.rs"` AND NOT `qname =~ ".*::tests::.*"`, ordered by line:

| Line  | qname                                                  |
|-------|--------------------------------------------------------|
| 84    | `daemon::default_work_root_inner`                       |
| 102   | `daemon::default_work_root`                             |
| 117   | `daemon::initial_intake_cursor`                         |
| 211   | `daemon::boot`                                          |
| 379   | `daemon::materialize_for_brief`                         |
| 481   | `daemon::acquire_project_permit`                        |
| 593   | `daemon::dispatch_brief`                                |
| 783   | `daemon::run`                                           |
| 982   | `daemon::group_messages_by_role`                        |
| 1038  | `daemon::overrides_from_messages`                       |
| 1121  | `daemon::read_walking_view`                             |
| 1176  | `daemon::compute_ready`                                 |
| 1219  | `daemon::partition_by_precondition`                     |
| 1299  | `daemon::precondition_runnable`                         |
| 1334  | `daemon::synthesize_precondition_skip`                  |
| 1380  | `daemon::build_precondition_skip_finding`               |
| 1440  | `daemon::await_fsm_settled`                             |
| 1505  | `daemon::fsm_settled`                                   |
| 1544  | `daemon::prepare_runs`                                  |
| 1632  | `daemon::fan_out_runs`                                  |
| 1679  | `daemon::format_failure_detail`                         |
| 1750  | `daemon::process_outcomes`                              |
| 1947  | `daemon::dispatch_reworks`                              |
| 2087  | `daemon::setup_brief`                                   |
| 2159  | `daemon::handle_brief`                                  |
| 2564  | `daemon::write_team_terminal_state`                     |
| 2592  | `daemon::finalize_shipped_team`                         |
| 2698  | `daemon::backfill_body_key`                             |
| 2712  | `daemon::emit_brief_rejected`                           |
| 2742  | `daemon::emit_intake_reject`                            |
| 2808  | `daemon::collect_chain_paths`                           |
| 2825  | `daemon::next_brief_paths`                              |
| 2847  | `daemon::load_next_brief`                               |
| 2865  | `daemon::inbound_satisfied`                             |
| 2875  | `daemon::downstream_subdag`                             |
| 2899  | `daemon::resolve_rework_target`                         |
| 2912  | `daemon::mint_permit`                                   |
| 2945  | `daemon::resolve_repo_for_brief`                        |
| 2999  | `daemon::fetch_brief_profile`                           |
| 3083  | `daemon::forge_url`                                     |

The two cleavage-anchored bodies:
- `pub async fn run` at line 783 — `BriefSequencer` anchor target per `daemon.rs:29-47`
- `pub async fn handle_brief` at line 2159 — `BriefExecutionDriver` anchor target per `daemon.rs:49-63`

## Type inventory

### Structs (8)

| Line | qname                          | Role                                                              |
|------|--------------------------------|-------------------------------------------------------------------|
| 47   | `daemon::BriefSequencer`       | Zero-method marker; `#[allow(dead_code)]`; spec anchor for `orchestration.md ## BriefSequencer` |
| 63   | `daemon::BriefExecutionDriver` | Zero-method marker; `#[allow(dead_code)]`; spec anchor for `orchestration.md ## BriefExecutionDriver` |
| 147  | `daemon::DaemonAdapters`       | Adapter bundle handed by `bin/orchestratord.rs` to `run` + `boot`; per `orchestration.md ## DaemonAdapters` |
| 171  | `daemon::DaemonContext`        | Owns `pub(crate) conn: ConnectionManager` (line 174) — the one daemon-scoped Redis connection |
| 529  | `daemon::DispatchContext`      | Owns `pub(crate) conn` (line 539) + `pub(crate) conn_for_verdict_emit` (line 543); consumed by `dispatch_brief` |
| 915  | `daemon::RoleRun`              | Per-role spawn record |
| 1277 | `daemon::PreconditionSkip`     | Outcome type for `partition_by_precondition` |
| 2071 | `daemon::BriefSetup`           | Return shape of `setup_brief` (team + resolved_profile); destructured in `handle_brief` body at L2171-2174 |

### Enums (2)

| Line | qname                            | Role                                                |
|------|----------------------------------|-----------------------------------------------------|
| 1703 | `daemon::OutcomeProcessing`      | State machine inside `process_outcomes` |
| 1900 | `daemon::ReworkOutcome`          | State machine inside `dispatch_reworks` |

### Consts (4)

| Line | qname                                          |
|------|------------------------------------------------|
| 1197 | `daemon::PRECONDITION_POLICY_AGENT_ID`         |
| 1203 | `daemon::PRECONDITION_UNSATISFIED_CAUSE`       |
| 1416 | `daemon::AWAIT_FSM_SETTLED_POLL_INTERVAL`      |
| 1417 | `daemon::AWAIT_FSM_SETTLED_BUDGET_TICKS`       |

## `&mut ConnectionManager` signature surface

20 callsites where `ConnectionManager` appears in a daemon.rs item signature or struct field:

| Line | Form                                                | Site                                            |
|------|-----------------------------------------------------|-------------------------------------------------|
| 73   | `use redis::aio::ConnectionManager;`                | module import |
| 174  | `pub(crate) conn: ConnectionManager`                | `DaemonContext` field |
| 482  | `conn: &mut ConnectionManager`                      | `acquire_project_permit` param |
| 539  | `pub(crate) conn: ConnectionManager`                | `DispatchContext` field |
| 543  | `pub(crate) conn_for_verdict_emit: ConnectionManager`| `DispatchContext` field |
| 1122 | `conn: &mut ConnectionManager`                      | `read_walking_view` param |
| 1177 | `conn: &mut ConnectionManager`                      | `compute_ready` param |
| 1220 | `conn: &mut ConnectionManager`                      | `partition_by_precondition` param |
| 1335 | `conn: &mut ConnectionManager`                      | `synthesize_precondition_skip` param |
| 1441 | `conn: &mut ConnectionManager`                      | `await_fsm_settled` param |
| 1545 | `conn: &mut ConnectionManager`                      | `prepare_runs` param |
| 1754 | `conn: &mut ConnectionManager`                      | `process_outcomes` param |
| 1953 | `conn: &mut ConnectionManager`                      | `dispatch_reworks` param |
| 2088 | `conn: &mut ConnectionManager`                      | `setup_brief` param |
| 2160 | `conn: &mut ConnectionManager`                      | `handle_brief` param |
| 2593 | `conn: &mut ConnectionManager`                      | `finalize_shipped_team` param |
| 2698 | `conn: &mut ConnectionManager, brief: &Brief`       | `backfill_body_key` full signature |
| 2713 | `conn: &mut ConnectionManager`                      | `emit_brief_rejected` param |
| 2743 | `conn: &mut ConnectionManager`                      | `emit_intake_reject` param |
| 2947 | `conn: &mut ConnectionManager`                      | `resolve_repo_for_brief` param |

Comments at lines 853, 1081, 1631 reference the post-cleavage state of
the ConnectionManager surface:
- L853 — `"IntakePort instead of &mut ConnectionManager —"` (annotation
  on an intake-side rewrite, IntakePort generification landed in #1041)
- L1081 — `"final shape, CP-8-compliant (Arc-multiplexed ConnectionManager)"`
  (anchor for council CP-8 ratification on per-brief `conn.clone()`)
- L1631 — `"ConnectionManager cloning the spawner path required is gone."`
  (annotation on the cleavage-step-5 Spawner-side cleanup)

## Marker-struct anchor status (cleavage v4 step 8)

`daemon.rs:29-47` (`BriefSequencer`) and `daemon.rs:49-63` (`BriefExecutionDriver`)
carry council-ratified `#[allow(dead_code)]` annotations and prose
identical in structure:

> *"A future PR may refactor [`run`]'s body into an impl block on this
> type; today the type is the anchor."* — `daemon.rs:36-37`
>
> *"a future PR may refactor [`handle_brief`] into an impl block on this
> type."* — `daemon.rs:57-58`

The cleavage RFC at `RFC-orchestrator-runtime-cleavage.md` lines 117-119
names the body-relocation explicitly out of scope:

> *"Crate splits. The single-crate `orchestrator-runtime` stays intact
> for this RFC. A Captain-CLI extraction is a candidate for a future
> RFC after this cleavage stabilises."*

The marker doc-comments cite the council-ratified
"transitional anchor pattern" (post-review pass P5c, 2-2 split-resolved
by Captain on §4-invariant strength per `council/orchestrator-runtime-cleavage/synthesis.md`).

`graph-specs check` resolves `orchestration.md ## BriefSequencer` to
`daemon::BriefSequencer` (line 47) and `## BriefExecutionDriver` to
`daemon::BriefExecutionDriver` (line 63) today. The H2 prose at
`specs/concepts/orchestration.md:73-100, 101-122` cites the body-bearing
fns by qname (`daemon::run`, `daemon::handle_brief`) but the anchor is
the marker type, not the fn.

## Existing port surface (in-crate, post-cleavage)

11 trait declarations in `crates/orchestrator-runtime/src/*.rs`:

| Port                | File                          | Line  | Anchored spec H2                          |
|---------------------|-------------------------------|-------|-------------------------------------------|
| `DolEmitPort`       | `orchestration_ports.rs`      | 120   | `orchestration.md ## DolEmitPort` |
| `DolRecordPort`     | `orchestration_ports.rs`      | 153   | `orchestration.md ## DolRecordPort` |
| `EventSource`       | `lifecycle_ports.rs`          | 67    | `brief_state_stream.md ## EventSource` |
| `StateProjector`    | `lifecycle_ports.rs`          | 80    | `brief_state_stream.md ## StateProjector` |
| `TraceReader`       | `lifecycle_ports.rs`          | 100   | `brief_state_stream.md ## TraceReader` |
| `TraceWriter`       | `lifecycle_ports.rs`          | 142   | `brief_state_stream.md ## TraceWriter` |
| `BriefInventory`    | `reaper_ports.rs`             | 116   | `brief_lifecycle.md ## BriefInventory` |
| `ReaperSink`        | `reaper_ports.rs`             | 187   | `brief_lifecycle.md ## ReaperSink` |
| `Spawner`           | `spawner.rs`                  | 106   | `spawner.md ## Spawner` |
| `Executor`          | `executor.rs`                 | 21    | `spawner.md ## Executor` |
| `IntakePort`        | `intake_validation.rs`        | 231   | `intake_validation.md ## IntakePort` |

The 20 `ConnectionManager` callsites in daemon.rs co-exist with this
port surface. `daemon.rs:11-22` imports list the ports daemon.rs
currently consumes:

```rust
use crate::intake_validation::{self, IntakeError};
use crate::{
    daemon_resume, dispatch_on_landing,
    executor::Executor,
    fsm_merge_status, lifecycle_driver,
    lifecycle_ports::{EventSource, StateProjector, TraceWriter},
    lifecycle_redis::{
        read_brief_state, RedisDolAdapter, RedisStateProjector, RedisTraceReader, RedisTraceWriter,
    },
    permit as permit_mod, projector, reaper_ports, state,
    workspace::{self, BriefWorkspace},
};
```

`Spawner`, `IntakePort`, `BriefInventory`, `ReaperSink`, `DolEmitPort`,
`DolRecordPort` are NOT in daemon.rs's import list — they enter via
`DaemonAdapters` (line 147) which `bin/orchestratord.rs` constructs at
L106-127 of `bin/orchestratord.rs`.

`RedisTraceReader` is constructed inline at `daemon.rs:2277` (inside
`handle_brief`) and `daemon.rs:2606` (inside `finalize_shipped_team`).
The cleavage RFC step 6 prose at L1075-1078 of daemon.rs annotates this
choice:

> *"The original v4 draft proposed threading `&mut impl TraceReader`
> through `handle_brief`'s [...] Callers in this file construct a
> `RedisTraceReader` inline at each site."*

i.e. the cleavage v4 step 6 chose inline construction over signature
threading; that decision lives in daemon.rs comments.

## Sibling modules carved out by cleavage v4

Other modules in `crates/orchestrator-runtime/src/` that own
daemon-adjacent concerns (post-cleavage):

| Module                       | LOC | Provenance |
|------------------------------|-----|------------|
| `dispatch_on_landing.rs`     | 487 | Cleavage step 7 — extracted `daemon.rs:2437-2738` (compose_meta_verdict family + DOL reducer); re-exported via `pub use` at `daemon.rs:27` for `tests/daemon_test.rs` |
| `daemon_resume.rs`           | 437 | Pre-cleavage; brief resume helpers |
| `lifecycle_driver.rs`        | 877 | Cleavage step 6 absorbed `messages_by_role_from_trace`; owns walking FSM driver |
| `lifecycle_ports.rs`         | ~480 (18.1K) | Ports for state stream + FSM events |
| `lifecycle_redis.rs`         | ~620 (23.1K) | Production Redis adapters for the lifecycle/trace/DOL ports |
| `intake_validation.rs`       | ~600 (22.6K) | Intake gate chain; owns `IntakePort` |
| `spawner.rs`                 | ~1850 (69.2K) | Per-role spawn surface; owns `Spawner` |
| `dispatch_preflight.rs`      | 199 | Pre-dispatch readiness checks |
| `orchestration_ports.rs`     | ~220 (7.6K) | DOL ports (cleavage step 7) |
| `reaper_ports.rs`            | ~520 (19.3K) | Reaper port surface |
| `reaper_redis.rs`            | ~390 (14.6K) | Redis-backed reaper |
| `fleet_idle_tracker.rs`      | ~240 (9.1K) | Cross-fleet idle observation |
| `meta_captain_dispatcher.rs` | ~340 (13.1K) | MetaCaptain composition path |
| `state.rs`                   | ~260 (9.8K) | SQLite-backed state cache |

## Spec ownership map (current state)

`specs/concepts/orchestration.md` H2s and their qname anchors:

| H2                          | Anchor qname                              | Anchor file:line                |
|-----------------------------|-------------------------------------------|---------------------------------|
| `DaemonAdapters`            | `daemon::DaemonAdapters`                  | `daemon.rs:147` |
| `BriefSequencer`            | `daemon::BriefSequencer` (marker)         | `daemon.rs:47` |
| `BriefExecutionDriver`      | `daemon::BriefExecutionDriver` (marker)   | `daemon.rs:63` |
| `DispatchOnLanding`         | `dispatch_on_landing` module              | `dispatch_on_landing.rs` |
| `DolEmitPort`               | `orchestration_ports::DolEmitPort`        | `orchestration_ports.rs:120` |
| `DolRecordPort`             | `orchestration_ports::DolRecordPort`      | `orchestration_ports.rs:153` |
| `EmitGuardOutcome`          | `orchestration_ports::EmitGuardOutcome`   | `orchestration_ports.rs:47` |
| `DolError`                  | `orchestration_ports::DolError`           | `orchestration_ports.rs:75` |
| `RedisDolAdapter`           | `lifecycle_redis::RedisDolAdapter`        | `lifecycle_redis.rs` |
| `IntentIndexerChainTrigger` | (chain-trigger surface)                   | (per `orchestration.md:281+`) |
| `ChainTriggerEmission`      | (emission surface)                        | (per `orchestration.md:325+`) |

daemon.rs items NOT cited by any current spec H2:

| Item                                                       | Kind     | Line  |
|------------------------------------------------------------|----------|-------|
| `daemon::DaemonContext`                                    | struct   | 171   |
| `daemon::DispatchContext`                                  | struct   | 529   |
| `daemon::RoleRun`                                          | struct   | 915   |
| `daemon::PreconditionSkip`                                 | struct   | 1277  |
| `daemon::BriefSetup`                                       | struct   | 2071  |
| `daemon::OutcomeProcessing`                                | enum     | 1703  |
| `daemon::ReworkOutcome`                                    | enum     | 1900  |
| `daemon::PRECONDITION_POLICY_AGENT_ID`                     | const    | 1197  |
| `daemon::PRECONDITION_UNSATISFIED_CAUSE`                   | const    | 1203  |
| `daemon::AWAIT_FSM_SETTLED_POLL_INTERVAL`                  | const    | 1416  |
| `daemon::AWAIT_FSM_SETTLED_BUDGET_TICKS`                   | const    | 1417  |
| 38 of 40 production fns (all except `run` and `handle_brief`, which are cited via the marker structs) |  |  |

Other specs that name daemon.rs fns by qname or describe behavior
co-located in daemon.rs:

- `intake_validation.md ## ValidateIntakeFull` — behavior-anchored
  (test-bound) per cleavage RFC P (CP-5); names `validate_intake_full`
  flow that includes `materialize_for_brief`, `backfill_body_key`,
  `emit_brief_rejected`, `emit_intake_reject`
- `brief_lifecycle.md` — no direct qname citations to daemon.rs items
  per the cleavage CP-3 ratification (TeamOrchestrationLoop moved to
  `orchestration.md ## BriefExecutionDriver`)
- `outcome.md` — owns `VerdictKind` + `Verdict`; no citation to
  `daemon::OutcomeProcessing` or `daemon::process_outcomes`
- `permits.md` — owns `WorkPermit` + `PermitScope`; no citation to
  `daemon::acquire_project_permit` or `daemon::mint_permit`
- `brief_workspace.md` — owns `BriefWorkspace`; no citation to
  `daemon::materialize_for_brief` (its caller)
- `brief_retry_budget.md` — owns `RetryBudget`; no citation to
  `daemon::dispatch_reworks` or `daemon::ReworkOutcome`
- `briefing.md` — owns `Brief` + `BriefId`; no citation to chain-trigger
  fns (`daemon::collect_chain_paths`, `next_brief_paths`,
  `load_next_brief`, `inbound_satisfied`, `downstream_subdag`)

## Functional clustering signal (name + line locality)

Line-adjacent fns sharing a name prefix or domain term:

| Line range | Fns | Shared term |
|------------|-----|-------------|
| 84-211     | `default_work_root_inner`, `default_work_root`, `initial_intake_cursor`, `boot` | boot wiring |
| 379        | `materialize_for_brief` | workspace setup |
| 481, 2912  | `acquire_project_permit`, `mint_permit` | permits |
| 593, 783   | `dispatch_brief`, `run` | sequencer entry |
| 982-1219   | `group_messages_by_role`, `overrides_from_messages`, `read_walking_view`, `compute_ready`, `partition_by_precondition` | readiness computation |
| 1299-1380  | `precondition_runnable`, `synthesize_precondition_skip`, `build_precondition_skip_finding` | precondition (also `PRECONDITION_*` consts L1197/L1203, `PreconditionSkip` struct L1277) |
| 1440-1505  | `await_fsm_settled`, `fsm_settled` | FSM-settled wait (also `AWAIT_FSM_SETTLED_*` consts L1416/L1417) |
| 1544-1679  | `prepare_runs`, `fan_out_runs`, `format_failure_detail` | run preparation + fan-out |
| 1750-1947  | `process_outcomes`, `dispatch_reworks` | outcome processing (also `OutcomeProcessing` enum L1703, `ReworkOutcome` enum L1900) |
| 2087-2159  | `setup_brief`, `handle_brief` | brief setup + orchestration (also `BriefSetup` struct L2071) |
| 2564-2698  | `write_team_terminal_state`, `finalize_shipped_team`, `backfill_body_key` | terminal write |
| 2712-2742  | `emit_brief_rejected`, `emit_intake_reject` | reject emission |
| 2808-2899  | `collect_chain_paths`, `next_brief_paths`, `load_next_brief`, `inbound_satisfied`, `downstream_subdag`, `resolve_rework_target` | chain trigger + DAG |
| 2945-3083  | `resolve_repo_for_brief`, `fetch_brief_profile`, `forge_url` | repo + forge resolution |

Inside `handle_brief` (read of `daemon.rs:2159-2250`), the outer-loop
body calls `compute_ready` (L2220), `partition_by_precondition` (L2239),
`synthesize_precondition_skip` (L2242), and (per the cleavage RFC step 8
MIXED offender relocation map) `prepare_runs`, `fan_out_runs`,
`process_outcomes`, `dispatch_reworks`, `await_fsm_settled` further
down the body. `handle_brief` opens with a `setup_brief` call (L2174)
returning a `BriefSetup` (L2071).

## Complexity readings

Per cleavage RFC `## Background` (L18-23) — post-EPIC #968 readings
taken at develop tip `3bf353e` (RFC authoring time, 2026-05-24):

- `daemon::run` — cyclomatic 28
- `daemon::handle_brief` — cyclomatic 26
- `spawner::pump_events` — cyclomatic 26

Per cleavage RFC `### daemon.rs::run` (L452-454) — projected
post-relocation if `daemon::run`'s intake-validation block moves to
`intake_validation::validate_intake_full`: cyclomatic 14-16. This was
the cleavage RFC's targeted reduction for that fn.

Per cleavage RFC `### daemon.rs::handle_brief` (L477-484) — no
projected post-relocation cyclomatic figure given; the relocations
itemised (`messages_by_role_from_trace` → `lifecycle_driver`,
terminal write → `lifecycle_driver::close_team_brief`) target context
purity, not cyclomatic decrease.

The 60bc183 figures are not re-measured in this discovery (out of scope
for the cfdb extract; ra-query complexity scan was the source for the
RFC v4 figures).

## Comments in daemon.rs referencing the marker-promotion successor

`daemon.rs:29-46` — `BriefSequencer` doc-comment names the future PR
(verbatim quote in `## Marker-struct anchor status` above).

`daemon.rs:49-62` — `BriefExecutionDriver` doc-comment names the future
PR (verbatim above).

`daemon.rs:38-45` — `#[allow(dead_code)]` rationale cites the
council-ratified P5c transitional anchor pattern (2026-05-24
post-review pass, 2-2 split-resolved by Captain on §4-invariant
strength).

No `// TODO` or `// FIXME` in daemon.rs names the marker promotion
explicitly. `git grep -nE "TODO|FIXME"` over daemon.rs returns 0 hits
referring to BriefSequencer or BriefExecutionDriver body relocation.

## Active roadmap citations

`docs/2025-05-23-roadmap.md ## Hot spots` (L194-198) cites
daemon.rs at "2 643 LOC" (the figure from cleavage authoring time;
current 3092 LOC reflects post-cleavage net adds elsewhere in the file
including the marker structs and the cleavage-shaped helpers carved
out, plus other develop merges since the cleavage landed) and names it
touched by clusters C1, C2, C5, C6, C8.

The roadmap text reads: *"these need structural attention regardless of
phase order"* (L196). The roadmap does not cite
`RFC-orchestrator-runtime-cleavage.md` by name in any of P0-P5.

`docs/2025-05-23-roadmap.md ## P1 — Foundation` (L82-103) names three
clusters: Executor port EPIC (#722/#723), memory substrate (#474),
drift-audit foundation (#897/#899/#901). No cluster owns the
marker-promotion follow-up.

`docs/2025-05-23-roadmap.md ## P4 — Spec-side maturation` (L155-173)
cites #793 verb-coverage harvest as a daemon.rs scope item: *"drains
the unfenced behavioral verbs across `daemon.rs` (2,643 LOC, 31 verbs,
0 pub-types — 100% invisible to today's noun-vaccine)."* The current
extract (40 fns / 8 structs / 2 enums / 4 consts) places daemon.rs at
14 pub-types (struct + enum + const, including the cleavage markers
and DispatchContext/DaemonContext) and the same body-bearing verbs;
the "0 pub-types" figure is pre-cleavage.

## Recent commits touching daemon.rs (last 20)

`git log --oneline -20 crates/orchestrator-runtime/src/daemon.rs`:

(Not enumerated here — see `git log` directly. The RFC cleavage series
`cafb55d` through `cb5dff2` accounts for the bulk of net-positive LOC
adds; develop tip is 60bc183.)

## Cross-references

- `docs/rfc/RFC-orchestrator-runtime-cleavage.md` — ratified v4 +
  post-review + post-review-post-review; all 9 steps landed.
- `council/orchestrator-runtime-cleavage/synthesis.md` (18.9K) — council
  synthesis carrying CP-1 through CP-9 + post-review revisions.
- `council/orchestrator-runtime-cleavage/{ddd,clean-arch,rust-systems,solid}-r{1,2}.md`
  — 8 lens verdict files (round 1 + round 2 per lens).
- `docs/2026-05-24-orchestrator-runtime-cleavage-discovery.md` (14.2K)
  — predecessor discovery; structure pattern source for this doc.
- `specs/concepts/orchestration.md` — 11 H2s ratified by cleavage v4.
- `specs/concepts/brief_lifecycle.md` — 18 H2s (LARGEST spec in corpus).
- `specs/concepts/brief_state_stream.md` — 13 H2s; owns `TraceReader`,
  `TraceWriter`, `RedisTraceReader`, `RedisTraceWriter`.
- `specs/concepts/intake_validation.md` — 6 H2s; owns `IntakePort`.
- `specs/concepts/permits.md`, `outcome.md`, `brief_workspace.md`,
  `brief_retry_budget.md`, `briefing.md` — spec H2s named in
  `## Spec ownership map` above.
- `CLAUDE.md ## Task Framing Protocol ### Step 0` — discovery
  artifact contract.
- `CLAUDE.md ## Spec-first discipline` — REUSE/EXTEND/MOVE/DELETE
  verb hierarchy.
