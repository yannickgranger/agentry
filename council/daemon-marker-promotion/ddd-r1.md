# DDD lens — round 1 verdict
# RFC: docs/rfc/RFC-daemon-marker-promotion.md
# Authored: 2026-05-26

## Independent discovery findings

cfdb query on develop tip 60bc183 confirms the production fn count and
line positions exactly as the discovery document reports. The 40 production
fns, 8 structs, 2 enums, 4 consts in daemon.rs all verified.

Critical finding the discovery document MISSED:

`PreconditionSkip` (`daemon.rs:1277`) already has an H2 anchor in
`specs/concepts/registry.md ## PreconditionSkip` (line 127). The spec
cites `crate::daemon::partition_by_precondition` and
`crate::daemon::synthesize_precondition_skip` by qname. The sibling H2
`registry.md ## RolePrecondition` (line 87) owns the dispatch-time gate
concept that the precondition cluster implements. Neither the discovery
doc (`docs/2026-05-26-daemon-marker-promotion-discovery.md`) nor the
spec-draft candidates doc name this existing ownership. The discovery's
"Spec ownership map" table at `discovery.md:280-295` lists
`daemon::PreconditionSkip` as "NOT cited by any current spec H2" —
this is incorrect. `registry.md ## PreconditionSkip` is a live H2
anchored to this item today.

The `mint_permit` cross-reference in `allowed_tools.md:4` is a prose
mention only, not an H2. The spec `permits.md` has no H2 for the
construction verb. Captain's Cand 1 position to MOVE `mint_permit` to
`permits.rs` + EXTEND `permits.md ## WorkPermit` is correct per
noun-verb co-location doctrine.

The candidate-8 role-outbox `_chain_trigger` cluster (`collect_chain_paths`,
`next_brief_paths`, `load_next_brief`, `inbound_satisfied`,
`downstream_subdag`) is a DISTINCT mechanism from the
`IntentIndexerChainTrigger` that already lives in `dispatch_on_landing.rs`.
`orchestration.md:320-323` explicitly marks this distinction: "Distinct
from the role-outbox `_chain_trigger` flow at `daemon.rs::finalize_shipped_team`
which reads planner / ci_watcher / auditor outbox `next_brief_refs` from
the trace." The outbox-based chain is an unnamed concept in the spec today.

## Position on Captain RFC v1

### Cand 1 — BriefSequencer body relocation: RATIFY with one amendment

RATIFY: single `brief_sequencer.rs` module, no sub-split. The functional
clusters (boot wiring, dispatch, permits, repo resolution) are
implementation-internal to the `BriefSequencer` bounded context. Creating
separate `daemon_boot.rs` and `repo_resolution.rs` in the same RFC inflates
module count ahead of spec doctrine that would justify them.

RATIFY: `DaemonContext` keeps its name. `orchestration.md ## DaemonAdapters`
prose at L41 cites it by name; renaming it invalidates the prose with zero
DDD gain.

RATIFY: `mint_permit` MOVES to `permits.rs`. The noun-owner is
`permits.md ## WorkPermit`; verb-noun co-location is correct.

AMENDMENT on `materialize_for_brief` placement (RFC-v1-additional Q3):
The RFC position is `brief_sequencer.rs`. From a DDD lens this is a
conformist relationship — `BriefSequencer` calls `materialize_for_brief`
as a step in its sequencing path, but the concept being materialized is
owned by `brief_workspace.md`. The call site is the sequencer's; the
semantic owner is `brief_workspace.md`. EXTEND `brief_workspace.md`
with a behavior-anchored prose section naming `materialize_for_brief`
as the construction verb for `BriefWorkspace`, and MOVE the fn to
`workspace.rs` (already exists per cleavage; `brief_workspace.md`
cites it). This is a single-file move, not a separate RFC step —
fold into Step 7 or Step 1 (smallest-blast-radius slot before
the big sequencer relocation).

### Cand 2 — BriefExecutionDriver body relocation: RATIFY

RATIFY: `setup_brief` becomes a method on `BriefExecutionDriver`.
`BriefSetup` is consumed exactly once inside `handle_brief` (L2174);
co-locating the factory method on the aggregate root is the DDD
pattern here. `BriefSetup` is a value object returned by that method,
not an aggregate root of its own.

RATIFY: `_verifying_key` parameter removed in the same slice.
Anti-dead-artifact invariant #4 requires this; the doc-comment at
`daemon.rs:2165-2167` explicitly names the parameter dead. Carrying dead
parameters across a relocation introduces a known lie into the new module.

### Cand 3 — Precondition cluster: CONTEST (BLOCKER)

Captain chose OPTION C: EXTEND `## BriefExecutionDriver` to absorb
precondition as a sub-section with no new H2. This is incorrect from the
DDD spec-ownership standpoint and from the factual standpoint.

**`PreconditionSkip` is already anchored at `registry.md ## PreconditionSkip`
(line 127).** The discovery document's claim that the precondition cluster
has "no spec H2 today" is wrong. Moving `PreconditionSkip` to
`brief_execution_driver.rs` while `registry.md ## PreconditionSkip` still
cites `crate::daemon::partition_by_precondition` and
`crate::daemon::synthesize_precondition_skip` by old qnames produces a
split-brain: the spec anchors to the old daemon module path after the move.

Beyond the factual error: `RolePrecondition` (`registry.md:87`) owns the
gate semantics as a capability declared on `AgentRole`. The precondition
cluster is a consumer of the Registry bounded context, not an internal
of `BriefExecutionDriver`. Burying `## PreconditionSkip` inside
`## BriefExecutionDriver` would subordinate a Registry concept to an
Orchestration concept — a cross-context ownership inversion.

Correct verdict: EXTEND `registry.md ## PreconditionSkip` prose to name
`partition_by_precondition`, `precondition_runnable`,
`synthesize_precondition_skip`, `build_precondition_skip_finding`,
`PRECONDITION_POLICY_AGENT_ID`, and `PRECONDITION_UNSATISFIED_CAUSE`
as the implementation surface (per the existing `PreconditionSkip` H2's
current prose naming `partition_by_precondition` and
`synthesize_precondition_skip` by qname already). MOVE the fn cluster to
a new `precondition.rs` co-module (owned under Registry, not Orchestration).
The `registry.md ## PreconditionSkip` H2 is the anchor; no new spec H2
needed.

If the council disagrees on a separate `precondition.rs`, the minimum
fix is: update `registry.md ## PreconditionSkip` to cite the new qnames
after relocation. Burying this under `## BriefExecutionDriver` without
updating `registry.md` is a merge blocker (orphaned spec anchor).

### Cand 4 — fsm_settled cluster: RATIFY with one amendment

RATIFY: OPTION A — EXTEND `## BriefExecutionDriver` for body relocation.
The settled-barrier is an internal coordination mechanism of the execution
driver's per-iteration loop; it does not own a concept that outside callers
name. It is not a separate aggregate.

RATIFY: `AWAIT_FSM_SETTLED_*` consts move with the body.

AMENDMENT: the candidate spec draft's OPTION B ("EXTEND
`brief_state_stream.md ## EventSource`") should be noted as the target
shape for the park-and-poll → event-driven refactor filed as the follow-up
issue. When that issue ships, the settled-barrier will migrate to
`brief_state_stream.md` as a proper EventSource consumer. The RFC should
name this deferred migration direction explicitly in the issues-to-file
section so the follow-up issue carries the right spec-edit mandate.
Moving the body as-is into `BriefExecutionDriver` is doctrine-correct
today; the deferred migration is the RFC-v2 addition.

### Cand 5 — Outcome processing cluster: AMEND

Captain chose OPTION A: EXTEND `outcome.md` with new H2s
`## OutcomeProcessing` and `## ReworkOutcome`.

Partial ratification: `OutcomeProcessing` under `outcome.md` is correct —
the enum is the verb's return-path decision type and belongs with `Verdict`
and `VerdictKind`. These three nouns form one aggregate: VerdictKind is the
leaf type, Verdict is the record, OutcomeProcessing is the state machine
over verdicts.

AMEND on `ReworkOutcome`: the rework-decision concept is distinct from
outcome processing. `ReworkOutcome` determines WHERE a rework rewinds to
and whether to rewind at all. `brief_retry_budget.md ## RetryBudget` owns
the policy (whether rework is permitted); `ReworkOutcome` owns the action.
The DDD-correct home is `brief_retry_budget.md ## ReworkOutcome` (new H2
under the retry-budget bounded context), NOT `outcome.md`. This matches
Candidate OPTION B semantics. The spec prose should include a "Distinct
from `outcome.md ## OutcomeProcessing`" callout: OutcomeProcessing decides
what terminal action to take; ReworkOutcome is the specific rework variant
of that decision, governed by the retry budget.

`format_failure_detail` stays with `OutcomeProcessing` in
`outcome_processing.rs` — it is a presentation helper for failure verdicts,
semantically inside the outcome bounded context.

`resolve_rework_target` follows `ReworkOutcome` to `brief_retry_budget.md`
territory — it is the function that chooses the rework rewind target, which
is a retry-budget concern. If the modules are kept together in one file
(which is acceptable physically), the spec anchor is `brief_retry_budget.md
## ReworkOutcome`.

### Cand 6 — Team-terminal cluster: RATIFY with one open question

RATIFY: EXTEND `## BriefExecutionDriver` for body co-location.
The team-terminal write is the execution driver's terminal cleanup; it is
not an independent aggregate.

RATIFY: defer `lifecycle_driver::close_team_brief` consolidation to
follow-up. That consolidation changes behavior (SETNX guard sharing);
this RFC is relocation only.

OPEN QUESTION (not a blocker): `backfill_body_key` fires on the intake-Accept
return path, not in `finalize_shipped_team`. Captain's position is to MOVE it
to `intake_validation.rs`. From DDD: the function mutates the brief's Redis
body after acceptance, making it an intake-bounded side-effect. Moving it
with the reject-emitters is the correct bounded context alignment.

### Cand 7 — Intake reject emission: RATIFY

RATIFY: MOVE `emit_brief_rejected` + `emit_intake_reject` to
`intake_validation.rs`. These fns emit intake-bounded events; their callers
are exclusively in the intake path. The existing `intake_validation.md ##
ValidateIntakeFull` behavior anchor covers them (the spec prose at
`intake_validation.md:122-123` explicitly names `emit_intake_reject` as
"the single write-side so future intake gates cannot diverge from this
contract").

Note: the Cand 7 open question asks whether cleavage step 8 (commit
`febc742`) already moved these fns. If they were moved in `febc742`, this
step is a no-op and the step should be removed from the landing sequence to
avoid confusion.

### Cand 8 — Chain-trigger cluster: AMEND (NAMING CONCERN)

RATIFY: CREATE `chain_trigger.rs` as a new module. The outbox-based
chain-trigger cluster is conceptually distinct from `dispatch_on_landing.rs`
(DOL composes meta-verdicts; chain-trigger dispatches next-briefs from role
outboxes). Keeping them separate preserves the bounded context boundary.

AMEND on spec anchor target: Captain chose to EXTEND `orchestration.md ##
ChainTriggerEmission`. This creates a naming collision risk.
`ChainTriggerEmission` at `orchestration.md:325` currently governs the
INTENT-INDEXER chain trigger pattern in `dispatch_on_landing.rs` — a
daemon-direct, idempotency-sentinel pattern. The outbox chain-trigger
(`collect_chain_paths`, `next_brief_paths`, `load_next_brief`,
`inbound_satisfied`, `downstream_subdag`) is a different emission pattern:
role-outbox-driven, no idempotency sentinel, reads `next_brief_refs` from
trace.

Folding both patterns under one `## ChainTriggerEmission` H2 creates a
homonym: "ChainTriggerEmission" would describe both a sentinel-guarded
daemon-direct pattern AND an outbox-driven dispatch pattern. A new H2
`## OutboxChainTrigger` in `orchestration.md` (or a new H2 in
`briefing.md` since it reads `next_brief_refs` from the Brief) would
preserve the distinction. The `## ChainTriggerEmission` "Pattern for new
chain-trigger emitters" section at `orchestration.md:370-386` prescribes
adding new emitters in `dispatch_on_landing.rs` — the outbox cluster does
not follow this pattern and should not be covered by that H2.

### Cand 9 — Repo/forge resolution: RATIFY

RATIFY: EXTEND `target_repo.md` with new H2 `## ResolveRepoForBrief`
(OPTION A). Noun-verb co-location. `target_repo.md` owns `TargetRepo`;
the resolution verbs produce a `TargetRepo` from a brief. The bounded
context alignment is correct.

No new `repo_resolution.md` needed. The EXTEND is sufficient; OPTION B
(CREATE) adds doctrine overhead for a small, well-bounded verb cluster.

### Cand 10 — DaemonContext / DispatchContext disposition: RATIFY

RATIFY: `DaemonContext` MOVES to `brief_sequencer.rs`, keeps its name.
`orchestration.md ## DaemonAdapters` prose names it; the rename cost
exceeds the gain.

RATIFY: `DispatchContext` MOVES to `brief_sequencer.rs` alongside
`dispatch_brief`. Cleavage CP-6 ratified the pub-visibility; this RFC
preserves it.

### RFC-v1-additional Q1 — Step ordering: RATIFY (handle_brief first)

RATIFY Captain position: step 6 (`BriefExecutionDriver`) before step 7
(`BriefSequencer`). LOC rationale is sound; clearing the larger body
from daemon.rs first gives step 7 a cleaner host file and reduces
merge-conflict surface.

### RFC-v1-additional Q2 — daemon.rs thin facade or delete: AMEND

Captain chose: thin facade survives. DDD lens concern: a thin facade module
that only re-exports is an ACL (Anti-Corruption Layer) for import path
stability, not an owning bounded context. This is acceptable as a
transitional pattern, but the RFC should explicitly call it out as a
TRANSITIONAL PATTERN with a filed issue for the public-path migration.
The facade's `pub use` re-exports for `boot`, `run`, `handle_brief` are
conformist delegation. If the public path is never migrated, the facade
permanently blurs which module owns these concepts. File an issue at RFC
merge.

RATIFY the thin-facade survives in THIS RFC; require a filed issue for
eventual public-path migration.

### RFC-v1-additional Q3 — materialize_for_brief placement: CONTEST

See Cand 1 amendment above. `materialize_for_brief` belongs in `workspace.rs`
under `brief_workspace.md` ownership, not in `brief_sequencer.rs`. The
Captain's rationale ("called from the sequencer's dispatch path") conflates
the caller context with the semantic owner. A caller does not own the concept
it calls. `brief_workspace.md` owns `BriefWorkspace`; the function that
materializes it is a construction verb for that concept.

## DDD-specific concerns

### Homonym detection — no new homonyms introduced by proposed module names

- `brief_sequencer.rs`, `brief_execution_driver.rs`: no collision with
  existing spec H2 names.
- `outcome_processing.rs`: no collision. `OutcomeProcessing` name matches
  the enum at `daemon.rs:1703`; no other spec uses this term.
- `ReworkOutcome`: used only in `daemon.rs:1900`; not in any other spec.
- `chain_trigger.rs`: mild collision concern with `IntentIndexerChainTrigger`
  (see Cand 8 AMEND). The module name is acceptable; the spec-anchor H2
  name needs disambiguation.
- `repo_resolution.rs`: no collision.

### Pre-existing split-brain in discovery document (BLOCKER for RFC v1 as-is)

`registry.md ## PreconditionSkip` is a live spec H2 anchored to
`crate::daemon::partition_by_precondition` and
`crate::daemon::synthesize_precondition_skip`. The discovery document's
spec ownership table lists `daemon::PreconditionSkip` as "NOT cited by
any current spec H2" (discovery.md:281-295). This is factually wrong.

Before any PR in this RFC's landing sequence moves the precondition cluster,
`registry.md ## PreconditionSkip` MUST be updated to cite the new qnames.
Moving the cluster without updating `registry.md` creates a split-brain:
`registry.md` will cite the old `daemon::` qnames while the cluster lives
in the new module. `graph-specs check` will flag this as an orphan anchor.

### Aggregate boundary analysis

- `BriefSequencer` (sequencing aggregate) and `BriefExecutionDriver`
  (execution aggregate) are correctly identified as separate aggregates.
  The cleavage RFC ratified this split; the marker-promotion RFC correctly
  inherits it.
- `OutcomeProcessing` (processing enum) is NOT a separate aggregate — it is
  a state machine inside the execution driver. Its correct home is either
  `outcome.md` (DDD: co-locate verb with its noun-type output,
  `VerdictKind`) or absorbed into `BriefExecutionDriver`. Captain's choice
  of `outcome.md` is the correct DDD call.
- `ReworkOutcome` is a state machine inside the rework-rewind path. Its
  concepts (rewind target, retry budget check) are owned by
  `brief_retry_budget.md`, not `outcome.md`.
- `PreconditionSkip` is a value object in the Registry aggregate
  (`registry.md ## RolePrecondition` owns the gate; `## PreconditionSkip`
  owns the record). It is not part of the Orchestration aggregate.

### Context mapping relationships

The proposed module structure creates these context relationships:

- `brief_execution_driver.rs` → **Conformist** consumer of `outcome.md`
  (`VerdictKind`), `brief_state_stream.md` (`TraceWriter`), `registry.md`
  (`RolePrecondition`, `PreconditionSkip`). Does not own these concepts.
- `outcome_processing.rs` → **Published Language** (EXTEND of `outcome.md`).
  `OutcomeProcessing` enum is published-language verb for the outcome context.
- `chain_trigger.rs` → Requires a NEW spec H2 (see Cand 8 AMEND) rather
  than conformist absorption into `## ChainTriggerEmission`. The outbox
  chain-trigger is a distinct concept from the intent-indexer chain-trigger.
- `brief_sequencer.rs` → **Customer-Supplier** with `permits.rs` (`mint_permit`)
  and `intake_validation.rs` (`validate_intake_full`). `BriefSequencer`
  delegates to these bounded contexts; it does not own them.

### Ubiquitous language fitness

All proposed module names (`brief_sequencer`, `brief_execution_driver`,
`outcome_processing`, `chain_trigger`, `repo_resolution`) match trading-domain
vocabulary for an orchestration context. No fitness concerns.

`ReworkOutcome` name is slightly ambiguous — it could mean "the outcome of
a rework" (a `VerdictKind`) or "the decision to rework." The current enum's
semantics are the latter (the state machine deciding the rework action).
Renaming to `ReworkDecision` would be more precise, but this is a
ubiquitous-language question for the council and not a BLOCKER.

## Open questions for round 2

1. **Cand 3 resolution path**: Council must align on whether the precondition
   cluster moves to a new `precondition.rs` under Registry ownership or stays
   in `brief_execution_driver.rs` with a `registry.md ## PreconditionSkip`
   anchor update. The move to `brief_execution_driver.rs` is physically
   acceptable IF AND ONLY IF `registry.md ## PreconditionSkip` is updated to
   cite the new qnames. Absorbing it into `## BriefExecutionDriver` spec prose
   (Option C with no H2 update) is not acceptable — the existing H2 in
   registry.md must be updated.

2. **Cand 5 / ReworkOutcome home**: Is `brief_retry_budget.md` the correct
   spec home for `ReworkOutcome`, or should it stay in `outcome.md` with a
   "Distinct from `brief_retry_budget.md ## RetryBudget`" callout?
   The DDD boundary is: RetryBudget owns the policy (max attempts); ReworkOutcome
   owns the action. These can coexist in the same spec if the H2s are distinct.

3. **Cand 8 / OutboxChainTrigger H2 name**: What is the correct H2 name for
   the outbox chain-trigger cluster — `## OutboxChainTrigger` or an entirely
   different term? The existing `## ChainTriggerEmission` H2 already carries a
   prescriptive "Pattern for new chain-trigger emitters" section; extending it
   to cover a conceptually distinct mechanism will blur the boundary.

4. **daemon.rs public path migration issue**: The council should verify the
   RFC will file a tracking issue for migrating callers off
   `orchestrator_runtime::daemon::{run, boot, handle_brief}` to the new
   module paths. Without it, the thin facade becomes permanent dead weight.

## Recommended changes to RFC v1

1. **BLOCKER — Cand 3**: Update `registry.md ## PreconditionSkip` prose to
   cite the moved qnames when the precondition cluster relocates. Determine
   the destination module before dispatch.

2. **BLOCKER — Cand 8**: Replace "EXTEND `## ChainTriggerEmission`" with
   "ADD `## OutboxChainTrigger` H2 to `orchestration.md`" to avoid the
   homonym with `## ChainTriggerEmission`'s sentinel-guarded pattern.

3. **AMEND — Cand 5**: Separate `ReworkOutcome` from `OutcomeProcessing`:
   anchor `## OutcomeProcessing` in `outcome.md`, anchor `## ReworkOutcome`
   in `brief_retry_budget.md`.

4. **AMEND — RFC-v1-additional Q3**: Move `materialize_for_brief` to
   `workspace.rs` under `brief_workspace.md` ownership (fold into Step 7 or
   extract as a new sub-step of Step 7).

5. **AMEND — Cand 8 (minor)**: Add `resolve_rework_target` routing
   rationale. The RFC (L167-172) correctly assigns it to
   `outcome_processing.rs` not `chain_trigger.rs`; the rationale is sound.
   Add it to the spec change table explicitly.

6. **INFORMATIONAL — Step 7 / daemon.rs facade**: File a tracking issue at RFC
   merge for migrating the `orchestrator_runtime::daemon::*` public import path
   to the new module paths. Mark it in the "Issues to file at RFC merge" list.
