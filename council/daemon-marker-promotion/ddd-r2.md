# DDD lens — round 2 verdict
# RFC: docs/rfc/RFC-daemon-marker-promotion.md v3
# Authored: 2026-05-26

## Audit scope

This verdict re-deliberates on RFC v3 across six dimensions: (1) scope
narrowing acceptance, (2) r1 amendment absorption, (3) Cand 5 / Cand 11
corrections, (4) new concerns introduced by v3, (5) chain-trigger cluster
classification, and (6) open questions posed by the Captain.

Code-base tip: develop 60bc183. All line references are to the actual
source files.

---

## BLOCKER findings

### BLOCKER DDD-R2-1 — `downstream_subdag` misclassified to chain-trigger; belongs with `rework_dispatch.rs`

RFC v3 Cand 8 states "items move to `chain_trigger.rs`" without
enumerating them. The r1 context included `downstream_subdag` in the
chain-trigger cluster. Source verification:

- `downstream_subdag` (`daemon.rs:2875`) has exactly ONE call site in
  the entire file: `dispatch_reworks` at `daemon.rs:2030`.
- `dispatch_reworks` moves to `rework_dispatch.rs` under Cand 5 (v3 RFC
  Cand 5 bullet: "ReworkOutcome cluster → `rework_dispatch.rs`").

Moving `downstream_subdag` to `chain_trigger.rs` while its sole caller
lives in `rework_dispatch.rs` creates an intra-module call across a
module boundary for no DDD reason. The concept computed by
`downstream_subdag` — "all roles reachable from a role in the team DAG"
— serves the rework rewind model, not the chain-trigger pattern.
`orchestration.md ## BriefSequencer` prose describes the FSM-rewind as
a rework concern; `orchestration.md ## OutboxChainTrigger` will describe
the outbox-dispatch path, which does not involve `downstream_subdag` at
all. Placing `downstream_subdag` in `chain_trigger.rs` is a coupling
with no spec justification.

**Required fix:** Move `downstream_subdag` to `rework_dispatch.rs`
alongside `dispatch_reworks`. Remove it from the Cand 8 items list. Add
it explicitly to the Cand 5 / Step 4b items list.

### BLOCKER DDD-R2-2 — `inbound_satisfied` misclassified to chain-trigger; belongs with `brief_execution_driver.rs`

Source verification:

- `inbound_satisfied` (`daemon.rs:2865`) has exactly ONE call site:
  `compute_ready` at `daemon.rs:1186`.
- `compute_ready` moves to `brief_execution_driver.rs` under Cand 2 /
  Step 6b-1 (RFC v3 Step 6b-1 item list includes `compute_ready`).

`inbound_satisfied` computes whether a role's upstream dependencies have
shipped — a topology-traversal helper used exclusively inside the
per-brief DAG-walk loop owned by `BriefExecutionDriver`. Moving it to
`chain_trigger.rs` creates the same cross-module coupling as
BLOCKER DDD-R2-1: the type has one caller in another module with no
shared DDD context.

**Required fix:** Move `inbound_satisfied` to `brief_execution_driver.rs`
alongside `compute_ready`. Remove it from the Cand 8 items list. Add it
explicitly to the Cand 2 / Step 6b-1 items list.

---

## AMEND findings

### AMEND DDD-R2-A1 — Step 8 facade is missing `emit_intake_reject` re-export

RFC v3 Step 8 re-exports `emit_brief_rejected` from `crate::intake_validation`
(RFC L333-335). It does NOT re-export `emit_intake_reject`, which is
currently `pub` at `daemon.rs:2742` and is the function that
`intake_validation::RedisIntakeAdapter` delegates to at
`intake_validation.rs:287` via `crate::daemon::emit_intake_reject`.

After Step 2 moves both fns to `intake_validation.rs`, the
`crate::daemon::emit_intake_reject` path used by `RedisIntakeAdapter`
becomes self-referential (both caller and callee in the same module),
which is fine internally. However, the existing `pub` visibility of
`emit_intake_reject` implies it may be called from outside the crate
(though no cross-crate test consumer was found in the search). The
facade enumeration in v3 is described as authoritative ("diff against
develop tip verifies no symbol leaks beyond this list" — RFC L343).
If `emit_intake_reject` is in-fact `pub` today but will NOT be
re-exported in the facade, this is either a deliberate visibility
downgrade (acceptable with doc) or an oversight.

**Required fix:** RFC v3 Step 8 should explicitly state whether
`emit_intake_reject` is (a) re-exported via the facade (add to list) or
(b) visibility narrowed to `pub(crate)` post-move (add a verb to Step 2).
The current silence is ambiguous and the test at
`tests/intake_reject_state_test.rs:18` imports `daemon::emit_brief_rejected`
— verifying it will still compile via the facade re-export path is
required.

### AMEND DDD-R2-A2 — Cand 8 items not enumerated; spec-edit table for `## ChainTriggerEmission` UPDATE lacks new prose content

RFC v3 Cand 8 says "Items move to new `chain_trigger.rs`" without listing
which items. Given the BLOCKERs above (`downstream_subdag` and
`inbound_satisfied` are misclassified), the actual chain-trigger cluster
is: `collect_chain_paths`, `next_brief_paths`, `load_next_brief`,
`finalize_shipped_team` body (minus the workspace teardown). But
`finalize_shipped_team` (`daemon.rs:2592`) is listed in Cand 2 / Step 6b-3
items ("team terminal: `write_team_terminal_state`, `finalize_shipped_team`,
`format_failure_detail`"). So the chain-trigger cluster ends up as just
the four navigation fns: `collect_chain_paths`, `next_brief_paths`,
`load_next_brief`, and the `OutboxChainTrigger` marker.

The RFC should enumerate the Cand 8 items explicitly. A cluster with
unresolved membership will cause brief disagreement at coder self-review.

Additionally, the affected spec edits table (RFC L211) states
`## ChainTriggerEmission` prose "UPDATES to cite `chain_trigger.rs`
location" but gives no content for what that prose update says. The
current `orchestration.md:320-323` prose reads: "Distinct from the
role-outbox `_chain_trigger` flow at `daemon.rs::finalize_shipped_team`
which reads planner / ci_watcher / auditor outbox `next_brief_refs` from
the trace." After the move, the reference must change from
`daemon.rs::finalize_shipped_team` to `chain_trigger.rs::finalize_shipped_team`
(or to `chain_trigger.rs::OutboxChainTrigger`). Specify the replacement
text or the coder will invent it.

### AMEND DDD-R2-A3 — `finalize_shipped_team` dual-ownership between Cand 2 and Cand 8 needs explicit resolution

`finalize_shipped_team` (`daemon.rs:2592`) appears in two RFC sections:

1. RFC v3 Cand 2 item list: "finalize_shipped_team (L2592)" — moves to
   `brief_execution_driver.rs` (Step 6b-3).
2. RFC v3 landing sequence Step 5 note: Cand 8 items (chain-trigger
   cluster) implicitly include `finalize_shipped_team` since the
   `## ChainTriggerEmission` update prose cites
   `daemon.rs::finalize_shipped_team` as the role-outbox flow.

The DDD lens reading: `finalize_shipped_team` contains two logically
distinct responsibilities — (a) chain-path collection and dispatch (the
`collect_chain_paths` + `redis_io::submit_brief` loop at L2612-2623) and
(b) workspace teardown (the `workspace::destroy_with_disposition` block at
L2625+). The RFC v3 assigns the whole function to `brief_execution_driver.rs`
(Step 6b-3), which is the correct assignment for the workspace-teardown
half. But the `## ChainTriggerEmission` spec prose update must then cite
`brief_execution_driver.rs::finalize_shipped_team` as the home of the
role-outbox flow, not `chain_trigger.rs`. This is consistent but the
RFC must say so explicitly.

This is an AMEND, not a BLOCKER: the assignment to `brief_execution_driver.rs`
is defensible (it is a terminal-team operation, same as
`write_team_terminal_state`). The spec prose update just needs the correct
module name.

---

## Per-position ratification

### r1 amendments absorbed — DDD assessment

**r1 BLOCKER Cand 3 (PreconditionSkip spec anchor):** ABSORBED. RFC v3
Cand 3 keeps the cluster moving to new `precondition.rs` AND explicitly
states `registry.md ## PreconditionSkip` (existing H2 at line 127,
verified) prose updates to cite new qnames. The existing H2 is confirmed
by direct file read (registry.md:127). The split-brain risk I flagged in
r1 is closed by the explicit UPDATE verb in the step table.

**r1 BLOCKER Cand 8 (`## OutboxChainTrigger` homonym):** ABSORBED. RFC v3
explicitly rejects "EXTEND `## ChainTriggerEmission`" and chooses "ADD
new H2 `## OutboxChainTrigger`" as a sibling. The linguistic boundary is
preserved: sentinel-guarded daemon-direct pattern stays under
`## ChainTriggerEmission`; outbox-driven dispatch gets its own H2.

**r1 AMEND Cand 5 (ReworkOutcome home):** ABSORBED and improved. v3
adopts `brief_retry_budget.md ## ReworkOutcome` (new H2) for `ReworkOutcome`
and `rework_dispatch.rs` as the module. The SDP-cycle premise that caused
SOLID to contest this was verified FALSE (confirmed: `dispatch_reworks`
does NOT call `dispatch_brief`; read `daemon.rs:1947-2064` directly). The
DDD boundary argument stands: `RetryBudget` owns the policy (`## RetryBudget`
H2 verified at `brief_retry_budget.md:34`); `ReworkOutcome` is the
action-decision, correctly homed under a new `## ReworkOutcome` sibling H2.

**r1 AMEND Cand 1 / Q3 (`materialize_for_brief` placement):** CORRECTED
AGAINST DDD'S OWN POSITION. My r1 verdict claimed `workspace.rs` under
`brief_workspace.md` ownership. The dry-run correctly overturned this:
`materialize_for_brief` returns `Option<crate::materialization::Materialization>`
(`daemon.rs:383` verified). The return type is the noun-owner indicator
in DDD: the function constructs the `Materialization` value object, which
`materialization.rs` (`repo_materialization.md ## Materialization`)
already owns. My r1 position was based on an incorrect noun identification
(I assumed `BriefWorkspace` was the dominant noun; the return type
evidence shows `Materialization` is). v3 correctly places it in
`materialization.rs`. I withdraw my r1 CONTEST on Q3.

**r1 AMEND Cand 6 / `backfill_body_key` placement:** ABSORBED. v3 moves
`backfill_body_key` to `brief_sequencer.rs` — caller at `daemon.rs:878`
inside `run()` (verified). Clean-arch's concern about "post-Accept
lifecycle position" is honoured by placing it with the sequencer body
that contains the post-Accept loop. From a DDD bounded-context lens: the
function writes a Redis body key as a sequencer-side side-effect after
intake Accept; it has no intake-validation concept in its semantic; moving
it to `intake_validation.rs` (my open question in r1 Cand 6) would have
been incorrect. The `brief_sequencer.rs` home is correct.

**r1 informational — `## ValidateIntakeFull` fabrication:** ACKNOWLEDGED
AND CLOSED. My r1 Cand 7 ratification cited this H2 as the spec anchor.
The dry-run found it does not exist; v3 correctly drops the citation,
uses a Behavior anchor (`tests/intake_reject_state_test.rs`), and files
a separate issue (#11 in the issues list). The r1 verdict error is
corrected.

**Cleavage P9a-redux honoured:** `DispatchContext` and `dispatch_brief`
stay `pub(crate)` throughout v3. Correct.

### Cand 11 — `materialize_for_brief` placement (NEW): RATIFY

`materialization.rs` exists (verified, 9.9K). `repo_materialization.md
## Materialization` exists (verified, line 46). The single caller is
`intake_validation.rs:486` (verified). Moving `materialize_for_brief`
to `materialization.rs` and EXTENDING the existing H2 prose to cite it
as a construction verb is the correct DDD pattern: noun-owner H2 names
the construction verb, no new H2 required. I explicitly withdraw my r1
CONTEST and ratify v3's correction.

### Cand 5 v3 — `format_failure_detail` placement: RATIFY

RFC v3 corrects the v2 claim that `format_failure_detail`'s caller is
`process_outcomes`. Verified: `daemon.rs:2363` inside `handle_brief` is
the single call site. Moving `format_failure_detail` to
`brief_execution_driver.rs` with `handle_brief` is the correct DDD
noun-verb co-location: the function formats a failure detail string for
the execution driver's verdict path. `outcome_processing.rs` would have
been wrong.

### Marker-promotion deferral (Open question 1): ACCEPT

Scope narrowing to body relocation only is DDD-correct for this RFC.
Marker structs as zero-method `#[allow(dead_code)]` anchor types (P5c
pattern) are a validated transitional pattern from the cleavage RFC.
Deferring constructor injection to a follow-up RFC (issue #7 in the
issues list) is the right sequencing: type-shape redesign has no
dependency on body relocation. The v3 revision is cleaner precisely
because it does not mix relocation with promotion.

### `OutboxChainTrigger` and `RepoResolution` marker structs (Open question 2): RATIFY WITH NOTE

The anchor-only marker pattern for new H2s is acceptable. The pattern
was council-ratified via cleavage `BriefSequencer`; applying it to
`OutboxChainTrigger` and `RepoResolver` is consistent.

DDD note: `RepoResolution` is adapter-flavoured (it resolves a repo for
a brief — a conformist Consumer of the `TargetRepo` published language).
The precedent `## RedisDolAdapter` cleavage P13a is the correct
structural model. The H2 ADD is correct.

### `backfill_body_key` final home (Open question 4): RATIFY

`brief_sequencer.rs` is correct per DDD. The function mutates a brief's
Redis body key as a side-effect of the post-Accept sequencing path at
`run()` L878. The sequencer bounded context owns the post-Accept
lifecycle; `backfill_body_key` is an infrastructure materialization of
that lifecycle step. `intake_validation.rs` would have been wrong
(intake-validation bounded context ends at the Accept verdict; body
backfill is a sequencer concern that happens after Accept).

### `ReworkOutcome` H2 home (Open question 6): RATIFY

`brief_retry_budget.md ## ReworkOutcome` (new H2) is the correct spec
home. Bounded context analysis: `RetryBudget` is the policy type
(`## RetryBudget` at line 34 owns "max attempts allowed"); `ReworkOutcome`
is the action-decision that the rework function returns. These are
distinct concepts within the same bounded context (rework policy and
rework action are siblings, not parent-child). A new sibling H2 in the
same spec file is the correct modeling. The "Distinct from
`## RetryBudget`" prose callout is required in the H2 body.

---

## Context mapping — v3 revised assessment

After v3 corrections (minus the two BLOCKERs):

- `precondition.rs` → **Conformist** consumer of `registry.md`
  (`RolePrecondition`, `PreconditionSkip`). Correct module boundary.
- `rework_dispatch.rs` → **Customer-Supplier** of `brief_retry_budget.md`
  (`RetryBudget` policy drives `ReworkOutcome` actions). `downstream_subdag`
  belongs here (sole caller: `dispatch_reworks`).
- `outcome_processing.rs` → **Published Language** fragment of `outcome.md`.
  `OutcomeProcessing` is the verb-noun for verdict-processing decisions.
- `chain_trigger.rs` → after BLOCKER corrections, this module should
  contain ONLY the navigation fns (`collect_chain_paths`,
  `next_brief_paths`, `load_next_brief`) + the `OutboxChainTrigger` marker.
  This is a **Published Language** producer for the outbox-driven chain
  pattern.
- `materialization.rs` (extended) → existing **Shared Kernel** between
  intake-validation (caller) and repo-materialization (owner). The
  `materialize_for_brief` verb joins the existing kernel correctly.

---

## Homonym check — v3 additions

- `OutboxChainTrigger` vs `ChainTriggerEmission`: the new H2 naming is
  distinct. No homonym.
- `RepoResolver` (new marker) vs `resolve_repo_for_brief` (fn name): the
  marker is the anchor; the fn is the verb. No homonym.
- `ReworkOutcome` vs `VerdictKind` (in `outcome.md`): distinct concepts
  in distinct specs. No homonym.
- `OutcomeProcessing` (enum) vs `Verdict` / `VerdictKind`: three nouns
  in the same spec (`outcome.md`) with three distinct H2s. No homonym
  risk — all live in the same bounded context.

---

## Ubiquitous language fitness — v3

All new module names are domain-correct:
- `rework_dispatch.rs`: trading-domain "rework dispatch" — correct.
- `outcome_processing.rs`: "process outcomes" is an orchestration verb —
  correct.
- `chain_trigger.rs`: "chain trigger" is the established term in
  `orchestration.md:320-323` — correct.
- `repo_resolution.rs`: "repo resolution" matches `## RepoResolution`
  H2 name — correct.

---

## Overall verdict: RATIFY WITH AMENDMENTS

v3 resolves all four r1 BLOCKERs and all substantive r1 AMENDs. The
dry-run corrections (false SDP cycle, fabricated H2, wrong caller
claims) are all verified fixed. Two new BLOCKERs are introduced by item
misclassification in the Cand 8 cluster enumeration:
`downstream_subdag` belongs with `rework_dispatch.rs` and
`inbound_satisfied` belongs with `brief_execution_driver.rs`. These are
mechanical fixes (no spec changes needed, no new H2s) and do not
require v4 if absorbed cleanly. Three AMENDs are also raised but none
is a structural defect — they require prose clarification in the RFC.

**Minimum required before ratification:**

1. BLOCKER DDD-R2-1: add `downstream_subdag` to Cand 5 / Step 4b items;
   remove from Cand 8 cluster.
2. BLOCKER DDD-R2-2: add `inbound_satisfied` to Cand 2 / Step 6b-1
   items; remove from Cand 8 cluster.
3. AMEND DDD-R2-A1: clarify `emit_intake_reject` facade disposition
   (re-export or visibility downgrade).
4. AMEND DDD-R2-A2: enumerate Cand 8 items explicitly; specify
   `## ChainTriggerEmission` prose replacement text.
5. AMEND DDD-R2-A3: explicitly state `finalize_shipped_team` stays in
   `brief_execution_driver.rs` and that `## ChainTriggerEmission` prose
   update cites `brief_execution_driver::finalize_shipped_team` as the
   new module path for the role-outbox flow.

If Captain folds items 1-2 into v4 (a small verb addition to two step
tables) and addresses 3-5 in the RFC prose, the DDD lens will RATIFY at
r3.
