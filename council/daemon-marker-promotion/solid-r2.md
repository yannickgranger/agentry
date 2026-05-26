# SOLID lens — round 2 verdict
# RFC: docs/rfc/RFC-daemon-marker-promotion.md v3
# Authored: 2026-05-26
# Basis: solid-r1.md + ddd-r1.md + clean-arch-r1.md + rust-systems-r1.md + dryrun-{rfc-audit,extractions,promotion,facade}.md

---

## Summary of r1 position and v3 disposition

My r1 issued seven amendments (A–G). v3 absorbed five correctly, reverted one
on factual grounds, and narrowed scope such that two became moot. Status of
each before the SOLID-specific analysis:

| r1 amendment | v3 disposition | Factual basis |
|---|---|---|
| A — Cand 3: precondition → `precondition_gate.rs` under `intake_validation.md` | PARTIALLY ABSORBED: v3 moves cluster to `precondition.rs` (RATIFY on module), BUT uses `registry.md ## PreconditionSkip` (existing H2) as anchor, not `intake_validation.md` (DDD's position wins over mine) | DDD confirmed existing H2 at `registry.md:127`; my OPTION B was premised on "no spec H2 today" which was wrong |
| B — Cand 8: preserve `dispatch_on_landing.rs` co-location invariant for `emit_*` fns | ABSORBED: v3 ADDs `## OutboxChainTrigger` (new sibling H2) instead of extending `## ChainTriggerEmission`; UPDATE prose for `## ChainTriggerEmission` cites new location while preserving invariant | Correct resolution; OCP concern addressed |
| C — Step 6: BriefExecutionDriver struct field list | SCOPE-NARROWED: v3 defers constructor injection entirely; markers stay zero-method; bodies are free fns | Factual basis: `DaemonConfig` and `ForgeClient` types do not exist; SOLID C was premised on phantom types from dry-run B-7.2 |
| D — Cand 5: dispatch_reworks → brief_execution_driver | REVERTED on factual grounds: `dispatch_reworks` does NOT call `dispatch_brief`; SDP cycle premise was FALSE | Verified at `daemon.rs:1947-2086`; v3 correct to revert |
| E — Issues to file: brief_sequencer SRP sub-split | ABSORBED: v3 issues list item #7 covers both the sub-split AND marker-to-body-bearing-type promotion | Acceptable |
| F — Issues to file: .expect() in overrides_from_messages loop | ABSORBED: v3 issues list item #5 | Acceptable |
| G — Roadmap P1 bullet: soften prerequisite language | ABSORBED: v3 roadmap bullet uses "reduces blast radius" framing | Correct |

---

## SOLID D reversion — verification

My r1 amendment D claimed: `dispatch_reworks` calls `dispatch_brief`, creating
a cycle `outcome_processing.rs → dispatch_brief → brief_sequencer.rs →
outcome_processing.rs`.

Code verification at `daemon.rs:1947-2086`: `dispatch_reworks` calls
`resolve_rework_target` (line 1957) and `RedisTraceWriter::new` (line 1983) and
FSM rewind utilities — it does NOT call `dispatch_brief`. The function returns
`Result<ReworkOutcome>` and is called FROM `handle_brief` at line 2333, not FROM
the sequencer. The cycle I alleged was fabricated. v3's reversion is correct and
the SDP analysis in r1 §7 must be updated accordingly.

The revised SDP direction for the rework cluster is:
- `rework_dispatch.rs` (new) depends on: `ConnectionManager`, `TeamTopology`,
  `ReworkOutcome` (self-owned), `redis_io`. Change trigger: rework policy change,
  `TeamTopology` shape change.
- `rework_dispatch.rs` does NOT depend on `brief_sequencer.rs`. No cycle.
- SDP is clean. The `rework_dispatch.rs` → `brief_retry_budget.md ## ReworkOutcome`
  spec anchor (DDD's position) is correct.

---

## SOLID-specific analysis of v3

### 1. SRP — module-level assessment of the 8-module layout

v3 proposes: `brief_sequencer.rs`, `brief_execution_driver.rs`,
`outcome_processing.rs`, `rework_dispatch.rs`, `chain_trigger.rs`,
`repo_resolution.rs`, `precondition.rs`, `materialization.rs` (plus the
existing `permit.rs` and `intake_validation.rs` absorbing two clusters).

**brief_sequencer.rs:** Items: `BriefSequencer` marker + `default_work_root_inner`,
`default_work_root`, `initial_intake_cursor`, `DaemonAdapters`, `DaemonContext`,
`boot`, `acquire_project_permit`, `DispatchContext`, `dispatch_brief`, `run`,
`backfill_body_key`. Change triggers: (A) XREAD intake loop policy; (B) dispatch
coordination policy. The two-reason SRP residual from r1 §1 is ACKNOWLEDGED by
v3 — issue #7 files the sub-split for a successor RFC. The single-module answer
is a deliberate scope deferral, not an oversight. RATIFY for this RFC's scope.

**brief_execution_driver.rs:** Items: `BriefExecutionDriver` marker + `RoleRun`,
`group_messages_by_role`, `overrides_from_messages`, `read_walking_view`,
`compute_ready`, FSM-settled cluster, `prepare_runs`, `fan_out_runs`,
`format_failure_detail`, `BriefSetup`, `setup_brief`, `handle_brief`,
`write_team_terminal_state`, `finalize_shipped_team`. Single change trigger:
per-brief team-walk semantics (spawn ordering, iteration policy, verdict
composition). The cognitive-35 monolith `handle_brief` is the core; all helpers
are internal to that loop. SRP passes: one reason to change. RATIFY.

**outcome_processing.rs:** Items: `OutcomeProcessing` enum, `process_outcomes`.
Change trigger: `VerdictKind` variant addition, verdict aggregation policy.
Single reason. SRP: PASS. RATIFY.

**rework_dispatch.rs:** Items: `ReworkOutcome` enum, `dispatch_reworks`,
`resolve_rework_target`. Change trigger: rework policy change, `TeamTopology`
shape change. Single reason. SRP: PASS. RATIFY. (This is the DDD-correct split
that v3 adopts after the factual correction to SOLID D.)

**chain_trigger.rs:** Items: `OutboxChainTrigger` marker, `collect_chain_paths`,
`next_brief_paths`, `load_next_brief`, `inbound_satisfied`, `downstream_subdag`.
Change trigger: role-outbox chain dispatch policy, `next_brief_refs` format
change. Single reason. SRP: PASS. RATIFY.

**repo_resolution.rs:** Items: `RepoResolver` marker, `resolve_repo_for_brief`,
`fetch_brief_profile`, `forge_url`. Change trigger: forge API + brief profile
resolution policy. Single reason. SRP: PASS. RATIFY. (Clean-arch r1 AMEND
proposed keeping these in `brief_sequencer.rs`; v3 extracts them. The SRP
argument for extraction is sound — forge-HTTP concerns should not change
`brief_sequencer.rs`.)

**precondition.rs:** Items: `PRECONDITION_POLICY_AGENT_ID`,
`PRECONDITION_UNSATISFIED_CAUSE`, `PreconditionSkip`, `partition_by_precondition`,
`precondition_runnable`, `synthesize_precondition_skip`,
`build_precondition_skip_finding`. Change trigger: `requires_bundle_path`
gate policy. Single reason. SRP: PASS. The module's spec anchor is
`registry.md ## PreconditionSkip` (existing H2, verified at `registry.md:127`).
My r1 position on OPTION B (`intake_validation.md`) was wrong — DDD's position
(Registry bounded context owns the concept) is correct. RATIFY v3.

**materialization.rs:** Items: `materialize_for_brief` added to existing module.
Change trigger: workspace materialization policy. Single reason. SRP: PASS.
RATIFY (v3 Cand 11; return type `Option<crate::materialization::Materialization>`
confirms the module ownership).

**SRP summary:** All 8 proposed modules pass SRP at this scope. The
`brief_sequencer.rs` two-reason residual is the single acknowledged exception,
deferred by explicit issue.

---

### 2. ISP — scope narrowing verdict

My r1 amendment C proposed constructor injection for `BriefExecutionDriver`
(collapsing 6 parameters to 2). v3 defers this entirely: markers remain
zero-method `#[allow(dead_code)]`; `handle_brief` stays a free fn; no struct
fields are introduced.

The SOLID lens accepts this deferral. The reasons:

- The phantom types (`DaemonConfig`, `ForgeClient` trait) that my r1 cited for
  the struct field list do not exist in the codebase (`grep -rE "struct DaemonConfig"
  crates/` returns empty; `handle_brief` takes `cfg: &orchestrator_infra::Config`
  at `daemon.rs:2163` and `forge_client: &reqwest::Client` at `daemon.rs:2169`).
- My r1's ISP argument was formally sound but the concrete types I named were
  wrong. The dry-run correctly flagged this as B-7.2.
- Issue #7 (follow-up) covers the marker-to-body-bearing-type promotion, which
  is where constructor injection belongs.

**ISP verdict for v3:** `handle_brief` remains a free fn with 6 positional
parameters (reduced to 5 by `_verifying_key` removal in step 6c). The 5-parameter
free fn is not an ISP violation per se — ISP violations require a caller to depend
on interface methods it does NOT use, not merely on parameters it cannot avoid
passing. For free fns, the equivalent would be a parameter bundle that callers
must partially-populate with dummy values; none of the 5 remaining parameters
are dead at call sites. RATIFY scope narrowing.

---

### 3. OCP — ChainTriggerEmission invariant preservation

My r1 amendment B concerned: RFC step 5 risks blurring the `## ChainTriggerEmission`
"Pattern for new chain-trigger emitters" invariant by extending that H2 with
navigation fn prose.

v3 resolution: ADD new sibling H2 `## OutboxChainTrigger` (RFC L179-182; spec
table entry L212). The existing `## ChainTriggerEmission` H2 is NOT extended to
absorb the navigation fns — instead it receives only a prose UPDATE to cite the
`chain_trigger.rs` location of the role-outbox flow (was "UNCHANGED" in v2,
corrected in v3 per RFC L66).

Verification against `specs/concepts/orchestration.md:325-386`: the current
`## ChainTriggerEmission` H2 specifies the "Pattern for new chain-trigger emitters"
invariant at lines 370-385 — prescribing `dispatch_on_landing.rs` co-location for
new `emit_*` fns. v3's ADD of `## OutboxChainTrigger` is a sibling H2 that gives
the outbox navigation cluster its own bounded context without touching the
prescriptive text in `## ChainTriggerEmission`.

OCP is satisfied: the prescriptive pattern invariant in `## ChainTriggerEmission`
is preserved verbatim; new chain-trigger emitter authors still read "add to
`dispatch_on_landing.rs`" as the binding pattern. The UPDATE to `## ChainTriggerEmission`
prose (citing `chain_trigger.rs` for the role-outbox flow) adds a CROSS-REFERENCE
clarification, not a redefinition of the emitter pattern.

**OCP verdict: RATIFY v3.** The new H2 pattern correctly satisfies the Open/Closed
requirement — the existing emitter pattern is closed to modification, the new
outbox-trigger concept is open via an extension (new H2).

---

### 4. SDP — revised dependency graph (post-SOLID-D reversion)

Post-RFC module dependency graph with the corrected rework cluster placement:

```
daemon.rs (thin facade — pub use only)
  ↓
brief_sequencer.rs        → permit.rs (mint_permit, stable noun)
  ↓ spawns task           → repo_resolution.rs (resolve_repo_for_brief)
  ↓ calls                 → intake_validation.rs (validate_intake_full)
brief_execution_driver.rs → precondition.rs (partition_by_precondition)
  ↓ calls                 → chain_trigger.rs (collect_chain_paths family)
  ↓ calls                 → outcome_processing.rs (process_outcomes)
  ↓ calls                 → rework_dispatch.rs (dispatch_reworks)
  ↓ calls                 → materialization.rs (materialize_for_brief) [via brief_sequencer]
```

Stability ordering (most stable → least stable):
- `precondition.rs` (registry-bounded gate policy, high stability, depends on
  stable domain types only): I ~ 0.8, A ~ 0.0. OK for a concrete impl module.
- `outcome_processing.rs` (verdict aggregation, depends on `VerdictKind` — stable
  noun): I ~ 0.7, A ~ 0.0. Concrete impl. OK.
- `rework_dispatch.rs` (rework policy, depends on `TeamTopology`, `ReworkOutcome`
  self-owned): I ~ 0.7, A ~ 0.0. Concrete impl. OK.
- `chain_trigger.rs` (DAG navigation, depends on `TeamTopology`): I ~ 0.7, A ~ 0.0.
  Concrete impl. OK.
- `repo_resolution.rs` (forge HTTP + Redis): I ~ 0.9, A ~ 0.0. Concrete impl. OK.
- `brief_execution_driver.rs` (concrete orchestration loop): I ~ 0.95, A ~ 0.0.
  D = |0 + 0.95 - 1| = 0.05. Zone of Main Sequence. OK.
- `brief_sequencer.rs` (concrete intake loop, MOST unstable): I ~ 0.95, A ~ 0.0.
  D = |0 + 0.95 - 1| = 0.05. Zone of Main Sequence. OK.

**SDP direction check:** All dependency arrows point FROM unstable to stable. The
concrete orchestration modules (`brief_execution_driver.rs`, `brief_sequencer.rs`)
depend on stable noun modules (`precondition.rs`, `outcome.md` types,
`TeamTopology`). No stable module depends on an unstable one.

**The SDP cycle I alleged in r1 is confirmed absent.** `rework_dispatch.rs` depends
on `TeamTopology` (stable) and its own `ReworkOutcome` enum — NOT on
`brief_sequencer.rs`. No cycle exists in the proposed graph. ADP: PASS.

---

### 5. CCP — grouping validation

**`outcome_processing.rs` vs `rework_dispatch.rs` split:**

My r1 grouped these together as a CCP-valid cluster with one shared domain
dependency signature. v3 splits them. Is the split CCP-compliant?

`process_outcomes` shares domain dependency signature:
- `VerdictKind`, `RoleRun`, verdict aggregation types

`dispatch_reworks` + `resolve_rework_target` share:
- `ReworkOutcome`, `TeamTopology`, `ConnectionManager`

These are NOT the same domain dependency signature. v3's split to separate
modules is CCP-correct — items that change for DIFFERENT reasons (verdict
aggregation policy vs rework dispatch policy) must NOT be forced together.
My r1's CCP grouping was CCP-incorrect; the new split is better.

**`brief_execution_driver.rs` CCP:**

The helpers ring (`group_messages_by_role`, `overrides_from_messages`,
`read_walking_view`, `compute_ready`, FSM-settled cluster, `prepare_runs`,
`fan_out_runs`) plus `format_failure_detail`, `BriefSetup`, `setup_brief`,
`handle_brief`, `write_team_terminal_state`, `finalize_shipped_team` all share
the domain dependency signature:
- `Brief`, `TeamTopology`, `RoleRun`, `ConnectionManager`, `VerdictKind`,
  `TraceWriter`, `Executor`

Change trigger for all of these is the per-brief team-walk semantics. CCP: PASS.

---

### 6. REP — independent versionability

v3 does NOT create new crates; all module extraction stays within
`orchestrator-runtime`. REP at the crate level is unchanged. The 10 new/modified
modules are versioned as part of `orchestrator-runtime`'s version. REP constraint:
if a downstream consumer needs only `outcome_processing.rs`'s types, they must
depend on all of `orchestrator-runtime`. This is an accepted trade-off explicit
in v3's non-goals ("crate splits deferred"). REP is not violated for the scope
of this RFC.

---

### 7. Open question answers (v3 council r2 items)

**Q1 — Marker-promotion deferral acceptance:** ACCEPTED from SOLID lens.
The deferral resolves the ISP phantom-types problem and avoids a category
of invalid Rust (`pub use Type::method`). The scope reduction is clean. The
follow-up issue #7 carries the ISP-clean constructor injection work.

**Q2 — `OutboxChainTrigger` and `RepoResolution` marker structs as anchor
pattern for adapter H2s:** ACCEPTED. The `#[allow(dead_code)]` marker struct
anchoring a new H2 is the established pattern (precedent: `BriefSequencer`,
`BriefExecutionDriver` from cleavage RFC). Both `OutboxChainTrigger` and
`RepoResolver` are introduced IN THE SAME BRIEF as their H2 (verified at RFC
L59), satisfying anti-dead-artifact invariant #4. No SOLID concern.

**Q3 — Step 6 sub-split granularity (6b-1/2/3 + 6c):** The 4-way split is
acceptable. The `feedback_brief_unexpected_exit_too_big.md` threshold ("3-file
50-LOC per brief") requires sub-PRs; the 4-way split at ~250/180/150/430 LOC
respects this. RATIFY.

**Q4 — `backfill_body_key` final home in `brief_sequencer.rs`:** No SOLID
objection. `backfill_body_key` has one caller in `run()` at `daemon.rs:878`;
co-location in `brief_sequencer.rs` is CCP-correct (same change trigger as the
intake loop).

**Q5 — `format_failure_detail` placement in `brief_execution_driver.rs`:**
RATIFY. Single caller is `handle_brief` at `daemon.rs:2363` (verified). Co-location
with the caller is CCP-correct. The `format_failure_detail_test.rs` cross-crate
consumer imports it via the `daemon::` facade; the step 8 `pub use` list includes
it (RFC L322). No CCP objection.

**Q6 — `ReworkOutcome` H2 home in `brief_retry_budget.md`:** RATIFY. The
`brief_retry_budget.md` home is CCP-correct: `ReworkOutcome` changes when rework
policy changes; the retry-budget bounded context owns rework policy. Distinct
from `outcome.md ## VerdictKind` / `## Verdict` which change when the verdict
taxonomy changes.

---

## Residual concern: precondition anchor wording

v3 Cand 3 states: "UPDATE `registry.md ## PreconditionSkip` prose to cite new
qnames at `precondition::*`." The existing H2 at `registry.md:127-150` cites
`crate::daemon::partition_by_precondition` and `crate::daemon::synthesize_precondition_skip`
by old qname. After `precondition.rs` is created, the qnames become
`crate::precondition::partition_by_precondition` etc.

This UPDATE is mandatory before or simultaneously with the precondition cluster
move (step 1.5). If the spec edit lands AFTER the code move, `graph-specs check`
will produce orphan-anchor failures during the window between the moves. The RFC's
landing sequence places the spec UPDATE in step 1.5 itself (RFC L232: "UPDATE
`registry.md ## PreconditionSkip`"). This is correct — both the code move and
the spec UPDATE are in the same brief. RATIFY the sequence; no new concern.

---

## Final verdict

**RATIFY v3.**

All four of my r1 AMEND/CONTEST positions are resolved:

- SOLID A (precondition anchor): DDD's `registry.md ## PreconditionSkip` position
  is the correct bounded-context owner; v3 honours it; `precondition.rs` module
  boundary is SRP-clean.
- SOLID B (OCP invariant): Resolved by v3 ADDing sibling `## OutboxChainTrigger`
  H2 instead of extending `## ChainTriggerEmission`; the prescriptive pattern for
  new emitters is preserved verbatim.
- SOLID C (ISP / constructor injection): Moot — scope narrowed to free fns only;
  phantom types removed; deferred cleanly to issue #7.
- SOLID D (SDP cycle): Reverted on correct factual grounds; `dispatch_reworks`
  does not call `dispatch_brief`; cycle was fabricated; v3's placement in
  `rework_dispatch.rs` under `brief_retry_budget.md ## ReworkOutcome` is
  DDD-correct and SDP-clean.

No new SOLID violations are introduced by v3's changes. The 8-module layout passes
SRP, CCP, SDP, and ADP. The OCP concern is resolved. ISP is deferred acceptably
via the scope-narrowing. REP is out-of-scope for this RFC's module-only split.

The two items below are informational, not blockers:

1. **`brief_sequencer.rs` two-reason SRP residual** (SOLID E): acknowledged in
   issue #7. Not a v3 blocker.
2. **`handle_brief` cognitive-35 monolith** (RS-3 from rust-systems r1): acknowledged
   in issue #4. Moving a cognitive-35 fn to a new module does not fix the complexity,
   but it is the prerequisite for future decomposition. Not a v3 blocker.
