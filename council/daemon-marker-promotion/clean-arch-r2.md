# Clean Architecture lens — round 2 verdict
# RFC: docs/rfc/RFC-daemon-marker-promotion.md (v3)
# Authored: 2026-05-26

## Overall verdict: RATIFY WITH TWO AMENDMENTS

v3 resolves every REQUIRED amendment from r1. The `pub use Type::method` syntax error is
fixed, `backfill_body_key` is correctly placed with `brief_sequencer.rs`, and
`RedisTraceReader` inline construction is explicitly named in the non-goals list. Two new
concerns emerge from v3's scope narrowing that require amendment before dispatch.

---

## r1 amendment tracking — v3 disposition

| r1 amendment | Required? | v3 status |
|---|---|---|
| Fix `pub use BriefExecutionDriver::handle_brief` syntax error (step 6) | REQUIRED | RESOLVED — markers stay zero-method; body fns are free fns; `pub use` re-exports free fns cleanly. |
| `materialize_for_brief` → `materialization.rs`, not `workspace.rs` | REQUIRED | RESOLVED (partially — see Cand 11 new concern below) |
| Verify `backfill_body_key` call chain before assigning destination | REQUIRED | RESOLVED — v3 verified caller at `daemon.rs:878` inside `run()`; correctly moves to `brief_sequencer.rs`. |
| Acknowledge `RedisTraceReader` inline construction carry-forward | REQUIRED | RESOLVED — issue #9 explicitly filed (`refactor(brief-execution-driver): RedisTraceReader port threading`); non-goal listed explicitly. |
| Cand 9: OPTION C over OPTION A for `resolve_repo_for_brief` | RECOMMENDED | NOT ADOPTED — v3 proceeds with OPTION A (`## RepoResolution` in `orchestration.md` as adapter-pattern H2). See new concern below. |
| Add prose to Cand 3 sub-section naming per-role-per-iteration distinctness | RECOMMENDED | RESOLVED — Cand 3 v3 uses a NEW `precondition.rs` module (not absorbed under `## BriefExecutionDriver`), which eliminates the sub-section prose concern. |
| Name intra-crate circular dependency resolution in step 2 | RECOMMENDED | UNVERIFIED — not explicitly stated in v3. The resolution still applies but is unnamed. |
| Confirm cleavage step 8 didn't already move reject emitters | RECOMMENDED | RETAINED — pre-flight `git log -p febc742` verification verb is in Cand 7. |

---

## New concerns — v3 scope

### Concern 1 (BLOCKER) — `inbound_satisfied` and `downstream_subdag` have callers OUTSIDE the chain-trigger cluster

The Cand 8 chain-trigger cluster at `daemon.rs:2808-2899` contains
`collect_chain_paths`, `next_brief_paths`, `load_next_brief`, `inbound_satisfied`, and
`downstream_subdag`. Both `inbound_satisfied` and `downstream_subdag` are called from
modules that are moving to DIFFERENT destinations:

- `inbound_satisfied` (`daemon.rs:2865`) is called from `compute_ready` (`daemon.rs:1176`)
  at `daemon.rs:1186`. `compute_ready` moves to `brief_execution_driver.rs` (Cand 2).
- `downstream_subdag` (`daemon.rs:2875`) is called from `dispatch_reworks`
  (`daemon.rs:1947`) at `daemon.rs:2030`. `dispatch_reworks` moves to
  `rework_dispatch.rs` (Cand 5).

If `inbound_satisfied` and `downstream_subdag` move to `chain_trigger.rs` (Cand 8), the
result is:
- `brief_execution_driver.rs` imports `chain_trigger::inbound_satisfied`
- `rework_dispatch.rs` imports `chain_trigger::downstream_subdag`

This is an inward dependency: `brief_execution_driver` → `chain_trigger`. From the
landing sequence, step 6 (brief_execution_driver) runs BEFORE step 5 (chain_trigger).
That ordering is inverted — the caller module is introduced BEFORE the callee module
exists. Step 5 must precede step 6, or `inbound_satisfied`/`downstream_subdag` must land
in a module that exists before step 6.

The architecturally clean resolution is to recognize that these are graph-traversal
primitives on `TeamTopology`, not chain-trigger-specific logic. Their natural home is
with the caller with the primary dependency: `inbound_satisfied` belongs in
`brief_execution_driver.rs` (it exists solely to support `compute_ready`'s ready-set
filter); `downstream_subdag` belongs in `rework_dispatch.rs` (its only non-chain-trigger
caller is `dispatch_reworks` per `daemon.rs:2030`, and the chain-trigger caller at
`daemon.rs:2614` is `finalize_shipped_team` which moves to `brief_execution_driver.rs`
per Cand 6).

**Required amendment:** RFC v3 step 5 must enumerate which items go into `chain_trigger.rs`
explicitly. `inbound_satisfied` must move with `compute_ready` to `brief_execution_driver.rs`
(or be declared there with `chain_trigger.rs` importing from `brief_execution_driver`).
`downstream_subdag` must move with `dispatch_reworks` to `rework_dispatch.rs`. The step
ordering dependency must be explicit: step 5 currently precedes step 6 in the landing
sequence — if either of these fns moves to `chain_trigger.rs`, that ordering is load-bearing
and the RFC must say so.

### Concern 2 (AMENDMENT) — `## RepoResolution` H2 in `orchestration.md` misapplies the `RedisDolAdapter` precedent

v3 adopts `orchestration.md ## RepoResolution` as an "adapter-pattern" H2, citing
`## RedisDolAdapter` as the precedent (`orchestration.md:260`). The analogy does not hold.

`## RedisDolAdapter` documents `struct RedisDolAdapter` — a concrete type that IMPLEMENTS
the `DolEmitPort` and `DolRecordPort` port TRAITS. The port traits define the boundary;
the adapter satisfies it. The H2 is in `orchestration.md` because DOL is an orchestration
concern and the adapter is the implementation of the orchestration port.

`## RepoResolution` would document `pub struct RepoResolver` (a zero-method marker) and
free fns `resolve_repo_for_brief`, `fetch_brief_profile`, `forge_url` — none of which
implement any port trait. `resolve_repo_for_brief` takes `conn: &mut ConnectionManager`
directly (`daemon.rs:2945-2948`). There is no `RepoPort` trait being implemented;
`ConnectionManager` is the infra substrate, not a port boundary. Anchoring this cluster
in `orchestration.md` (which owns the port-trait definitions for DOL) implies a port
boundary that does not exist. This is a spec-level port-purity violation: a spec H2 in
the orchestration bounded context would assert that repo resolution is a port-mediated
concern when it is actually a direct-infra helper cluster.

My r1 RECOMMENDED position (OPTION C: keep in `brief_sequencer.rs` without a new H2 in
a port-trait spec) remains the architecturally cleaner path. If a dedicated module
`repo_resolution.rs` is desired for screaming-architecture reasons, the correct spec
anchor is a new `repo_resolution.md` that explicitly acknowledges this is a
connection-bearing helper (not a port-trait implementation), or else the fns remain
in `brief_sequencer.rs` with no spec H2 until a `RepoPort` trait is defined. Placing
an infra-bearing cluster in `orchestration.md` alongside `DolEmitPort`, `DolRecordPort`,
and `RedisDolAdapter` conflates port-trait-backed orchestration with raw-connection
infrastructure operations.

**Required amendment:** either (a) add a separate `repo_resolution.md` that
documents this as a connection-bearing adapter cluster (not a port-trait H2 in
`orchestration.md`), or (b) keep the fns in `brief_sequencer.rs` with no new H2. If
option (a), the brief must include a "Distinct from port-trait adapters such as
`RedisDolAdapter`" callout in the prose to prevent future misreading.

---

## Confirmed ratifications — v3 positions

### Cand 1 — `BriefSequencer` body relocation: RATIFY

`brief_sequencer.rs` with `BriefSequencer` as a zero-method marker plus free fns is the
correct resolution of the `pub use Type::method` syntax error. The marker-to-body-bearing
deferral (scope narrowing) is acceptable. The visibility table for step 7 items is
internally consistent: `run` is `pub` (cross-crate caller at `bin/orchestratord.rs:65`),
`dispatch_brief` stays `pub(crate)` (cleavage P9a-redux RETRACTION honoured), `DaemonContext`
stays `pub(crate)`.

`backfill_body_key` placement is correct. The verified caller at `daemon.rs:878` is inside
`run()`'s post-Accept sequencer loop — not inside the intake validation gate chain. Placing
it in `brief_sequencer.rs` matches "brief-setup-bounded" framing from r1. RATIFY.

### Cand 2 — `BriefExecutionDriver` body relocation: RATIFY

`BriefExecutionDriver` as zero-method marker plus free fns in `brief_execution_driver.rs`
is clean. `format_failure_detail` moves with `handle_brief` to `brief_execution_driver.rs`
(verified single caller: `handle_brief` at `daemon.rs:2363`). `_verifying_key` removal is
correct. The visibility table at step 6 enumerates cross-crate consumers correctly.

The `handle_brief` free fn signature carries `conn: &mut ConnectionManager` — this remains
the known CP-8 infra reach-through. The RFC names it explicitly in non-goals
("ConnectionManager removal from port signatures"). RATIFY with the acknowledgment that
the infra type in the free fn signature is a documented deferral, not a new violation.

### Cand 3 — Precondition cluster: RATIFY

New `precondition.rs` module resolves the DDD split-brain. `registry.md ## PreconditionSkip`
(verified at `registry.md:127`) will be updated to cite new qnames at `precondition::*`.
Creating a separate module avoids the r1 concern about per-role-per-iteration semantics
being buried under `## BriefExecutionDriver` without a visible boundary. RATIFY.

### Cand 4 + 6 — `fsm_settled` + team-terminal: RATIFY

Both move with `brief_execution_driver.rs` body. `AWAIT_FSM_SETTLED_*` consts move with the
body. No new spec H2 for these clusters — correct; the existing `## BriefExecutionDriver`
prose covers them as implementation-internal helpers. RATIFY.

### Cand 5 — Outcome/rework cluster (v3 DDD adoption): RATIFY

The SOLID SDP-cycle false premise is correctly retracted. `dispatch_reworks` does NOT call
`dispatch_brief` — verified by reading `daemon.rs:1947-2086`. `ReworkOutcome` +
`dispatch_reworks` + `resolve_rework_target` → `rework_dispatch.rs` under
`brief_retry_budget.md ## ReworkOutcome` is architecturally sound: the rework decision
belongs with the retry budget policy, not with the outcome processing or the outcome
enum. `brief_retry_budget.md` already has `## RetryBudget` (the budget counter); adding
`## ReworkOutcome` (the disposition action) is a coherent extension of the same bounded
context. RATIFY.

### Cand 7 — Intake reject emission: RATIFY

`emit_brief_rejected` + `emit_intake_reject` → `intake_validation.rs`. The intra-crate
circular dependency resolution (r1 observation at `intake_validation.rs:287-303`) still
applies. The pre-flight `git log -p febc742` verb is retained. RATIFY.

### Cand 8 — Chain-trigger cluster: RATIFY WITH CONCERN 1 AMENDMENT

CREATE `chain_trigger.rs` for the outbox-chain navigation fns. `## OutboxChainTrigger` as
a new H2 sibling to `## ChainTriggerEmission` is architecturally clean: `ChainTriggerEmission`
governs sentinel-guarded emit in `dispatch_on_landing.rs`; `OutboxChainTrigger` governs the
outbox-scanning walk in `chain_trigger.rs`. These are distinct bounded concerns; sibling
H2s do not blur the boundary. The `OutboxChainTrigger` marker struct (zero-method,
`#[allow(dead_code)]`) follows the same anchor pattern as `BriefSequencer` — acceptable
for this RFC's scope. The `## ChainTriggerEmission` prose UPDATE to cite `chain_trigger.rs`
location is correct (was erroneously UNCHANGED in v2). RATIFY with the Concern 1 amendment
applied to item enumeration.

### Cand 9 — Repo/forge resolution: RATIFY (pending Concern 2 amendment)

CREATE `repo_resolution.rs` is acceptable for screaming-architecture reasons. The module
name screams the responsibility. The amendment is to WHERE the H2 lands — not to the module
creation itself. Whether the H2 lands in `orchestration.md`, a new `repo_resolution.md`,
or is deferred does not affect the code structure. RATIFY the module creation; AMEND the
spec anchor placement per Concern 2.

### Cand 10 — `DaemonContext` / `DispatchContext`: RATIFY

Both move to `brief_sequencer.rs`, both stay `pub(crate)`, honouring cleavage P9a-redux
RETRACTION. No new violation introduced. RATIFY.

### Cand 11 — `materialize_for_brief` → `materialization.rs`: RATIFY WITH OBSERVATION

v3 correctly resolves the r1 amendment (workspace.rs → materialization.rs) based on the
verified return type `Option<crate::materialization::Materialization>`. The caller is
`intake_validation.rs:486`. **Observation:** `materialization.rs:13` already imports
`crate::intake_validation::{copy_dir_recursive, count_keyspace_items}`. Moving
`materialize_for_brief` INTO `materialization.rs` creates the appearance of a circular
module dependency: `intake_validation` calls `materialization::materialize_for_brief` AND
`materialization` imports from `intake_validation`. In Rust, intra-crate circular module
dependencies compile without error (unlike crate-level cycles), but the semantic coupling
is a code-smell. This is an existing coupling (not introduced by this RFC) that the move
makes explicit. The RFC should name this in §Inherited bugs or add a note that
`copy_dir_recursive` and `count_keyspace_items` are utility fns shared across both modules
and may warrant a separate `util.rs` extraction in a follow-up. Not a blocker for this
RFC's body-relocation scope.

---

## Hexagonal layer integrity — overall v3 assessment

**Dependency rule:** After all 10 steps, the dependency graph is:

```
brief_sequencer → brief_execution_driver → (outcome_processing, rework_dispatch, precondition, chain_trigger)
brief_sequencer → repo_resolution
brief_sequencer → materialization (via the single intake_validation.rs:486 callsite already in-flight)
intake_validation → materialization (existing)
materialization → intake_validation (existing shared-util import)
```

The Concern 1 issue aside, no dependency points outward across the application ring
boundary. The port traits in `orchestration_ports.rs`, `lifecycle_ports.rs`,
`reaper_ports.rs` remain unmodified and pure — no infra types in their method signatures.

**Composition root:** `bin/orchestratord.rs:65` continues to call `daemon::run` (re-exported
via step 8 facade). The adapter selection and DI wiring stays in the binary. PRESERVED.

**Screaming architecture:** `brief_sequencer.rs` (single ingress), `brief_execution_driver.rs`
(per-brief team walk), `outcome_processing.rs` (verdict machinery), `rework_dispatch.rs`
(retry decisions), `precondition.rs` (gate policies), `chain_trigger.rs` (next-brief
navigation), `repo_resolution.rs` (target-repo fetching). All scream responsibility. POSITIVE.

**`daemon.rs` thin facade:** 19 `pub use` re-exports + module doc-comment. The name
`daemon` persists as a public-path stability layer. The screaming-architecture concern
(r1 §5) about deleting `daemon.rs` is correctly deferred (issue #8 filed). ACCEPTABLE.

---

## Required amendments summary

1. **REQUIRED — Cand 8: explicit item enumeration for `chain_trigger.rs`.** Specify whether
   `inbound_satisfied` and `downstream_subdag` move to `chain_trigger.rs`,
   `brief_execution_driver.rs`, or `rework_dispatch.rs`. If to `chain_trigger.rs`, make
   step 5 a blocking prerequisite of step 6 in the landing sequence and add explicit import
   paths. If to their primary-caller modules (recommended), update Cand 2 and Cand 5 item
   lists.

2. **REQUIRED — Cand 9: `## RepoResolution` H2 placement.** Either (a) add a new
   `repo_resolution.md` spec that explicitly scopes this as a connection-bearing adapter
   cluster (not a port-trait H2), or (b) keep `brief_sequencer.rs` as the home without a
   new H2 until a `RepoPort` trait exists. Do not place an infra-bearing cluster in
   `orchestration.md` alongside port-trait H2s.

---

## Open questions — council positions requested

1. **Concern 1 resolution:** Should `inbound_satisfied` and `downstream_subdag` land with
   their primary callers (`brief_execution_driver.rs` and `rework_dispatch.rs`) or in a
   shared graph-traversal helper used by both? The DDD lens should weigh in on which
   bounded context OWNS these graph primitives.

2. **Cand 11 `materialization.rs` ↔ `intake_validation.rs` cross-import:** Should the
   shared utility fns (`copy_dir_recursive`, `count_keyspace_items`) be extracted to a
   `util.rs` or `fs_util.rs` module to eliminate the mutual import? Or is the mutual import
   acceptable for this RFC's scope?
