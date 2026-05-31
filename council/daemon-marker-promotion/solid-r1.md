# SOLID lens — round 1 verdict
# RFC: docs/rfc/RFC-daemon-marker-promotion.md
# Authored: 2026-05-26

## Independent discovery findings

### Complexity (ra-query)

Current develop tip 60bc183:

| fn | cognitive | suggestion |
|----|-----------|------------|
| `handle_brief` (L2159) | **35** | Very high — strongly consider refactoring |
| `process_outcomes` (L1750) | 14 | Elevated |
| `dispatch_brief` (L593) | 14 | Elevated |
| `run` (L783) | 13 | Elevated |
| `dispatch_reworks` (L1947) | 12 | Elevated |
| `boot` (L211) | 11 | Elevated |
| `prepare_runs` (L1544) | 10 | Acceptable |
| `group_messages_by_role` (L982) | 9 (max_nesting 5) | High nesting |
| `overrides_from_messages` (L1038) | 8 | Elevated |

Note: the discovery cited cyclomatic 26/28 at an earlier tip; ra-query cognitive scores
diverge from cyclomatic but tell the same story. `handle_brief` is the single largest
offender at cognitive 35. Total file cognitive: 218 across 40 fns (avg 5.45).

### Critical unwrap (ra-query)

`overrides_from_messages` at L1053 has a `.expect()` inside a loop — severity CRITICAL.
This fn moves to `brief_execution_driver.rs` in step 6 regardless of what the council
decides on module boundaries. The critical unwrap travels with it. This is a live risk
the RFC should acknowledge explicitly but the body-relocation does not fix it. Flagged
as an inherited bug in the same category as the park-and-poll loop.

### Clone profile (ra-query)

Loop-clones hotspot: `run` (6 clones-in-loop), `process_outcomes` (4), `dispatch_reworks`
(3), `partition_by_precondition` (4), `group_messages_by_role` (5). These are Arc-fan-out
clones in the spawn path and HashMap-insertion clones in iteration — not gratuitous, but
the density confirms that `handle_brief` (11 clones, 3 in loop) is the load-bearing body
and the complexity metrics are accurate.

### cfdb module item density

daemon.rs leads the workspace at 50 items (fn+struct+enum+trait), ahead of captain.rs (43),
watchdog.rs (42), spawner.rs (40). After the full 8-step RFC, daemon.rs should drop to ≤5
items (the thin-facade `pub use` re-exports + module doc-comment). The target is achievable
given the cluster maps; the question is whether the 5 new modules produce their own future
god-module risks — addressed in the SRP section below.

### ISP finding: `handle_brief` parameter list

Current signature at L2159:
```
conn: &mut ConnectionManager,
executor: Arc<dyn Executor + Send + Sync>,
brief: Brief,
cfg: &DaemonConfig,
signing_key: Arc<SigningKey>,
_verifying_key: &VerifyingKey,   ← dead per doc-comment L2165-2167
forge_client: Arc<dyn ForgeClient + Send + Sync>,
```

7 positional parameters, one of them dead. The RFC removes `_verifying_key` in step 6 —
correct. The remaining 6 span four distinct concerns: connection (infra), executor (spawner
surface), identity (signing_key), and config (cfg + forge_client). This is not yet a trait
boundary violation but it is a latent ISP pressure point: callers (the spawned task inside
`run`) must hold all 6 concerns simultaneously, even if a future variant of the driver
needs only a subset. Addressed in concerns section below.

---

## Position on Captain RFC v1

**Overall verdict: RATIFY WITH THREE AMENDMENTS**

The RFC's structural direction is correct. The cluster assignments are sensible. The
landing sequence (small extractions first, body relocations last) obeys the Stable
Dependencies Principle. Three specific positions require amendment before dispatch:

1. **Cand 3 verdict (EXTEND BriefExecutionDriver for precondition) — CONTEST.** See SRP §3 below.
2. **Cand 8 `ChainTriggerEmission` pattern note — AMEND.** The RFC's step 5 breaks the
   `orchestration.md ## ChainTriggerEmission` "Pattern for new chain-trigger emitters"
   invariant. See OCP concern below.
3. **Step 6 scope check flag — AMEND.** The RFC acknowledges the size risk
   (`feedback_brief_unexpected_exit_too_big.md`) and proposes 6a/6b scaffold-then-fill.
   The SOLID lens concurs on the split but contests the current 6a/6b boundary definition.
   See ISP concern below.

---

## SOLID-specific concerns

### 1. SRP — `brief_sequencer.rs` has two reasons to change

Captain positions on Cand 1 propose a single `brief_sequencer.rs` with internal
`// ----- cluster -----` sections covering: boot wiring (`default_work_root_inner`,
`default_work_root`, `initial_intake_cursor`, `boot`); dispatch loop (`run`); permit
acquisition (`acquire_project_permit`); dispatch logic (`dispatch_brief`); context structs
(`DaemonContext`, `DispatchContext`). `mint_permit` moves to `permits.rs` and
`resolve_repo_for_brief` family moves to `repo_resolution.rs`, which correctly extracts
two of the reasons to change.

After those extractions, `brief_sequencer.rs` still has two independent reasons to change:

- **Reason A:** The XREAD intake loop policy changes (cursor key name, backpressure strategy,
  Redis reconnect semantics). This drives `run` body changes.
- **Reason B:** The dispatch coordination changes (permit acquisition policy, `tokio::spawn`
  fan-out semantics, `DispatchContext` shape, `dispatch_brief` body). This drives
  `dispatch_brief` + `DispatchContext` changes.

These are distinct change triggers: Redis stream API evolution drives A; orchestration
concurrency policy drives B. The cleavage RFC's original SOLID r1 verdict (the predecessor
council) named this split explicitly as the post-cleavage SRP residual on `run`.

SOLID position: the Captain's single-module answer is acceptable for THIS RFC's scope
because the blast radius is bounded and the internal cluster sections make the split
visible for the next pass. But `brief_sequencer.rs` is NOT SRP-clean at the SOLID
boundary — it will need a sub-split in a successor RFC. The RFC should acknowledge
this explicitly in a filed issue at merge rather than the current silence on it.

**Verdict: AMEND** — add an issue-to-file entry: "refactor(brief-sequencer): sub-split
into `brief_intake_loop.rs` (XREAD cursor + gate delegation) and
`brief_dispatch_coordinator.rs` (permit + spawn + dispatch_brief)."

### 2. ISP — `handle_brief` parameter list vs. context struct collapse

The RFC removes `_verifying_key` in step 6 (RATIFY — correctly satisfies anti-dead-artifact
invariant #4). The remaining 6 parameters are all consumed by the fn body and none are
passed through without use. Strict ISP violation requires that the caller depend on
interfaces it does NOT use; 6 parameters the body actually uses is not an ISP violation per
se.

However: the RFC proposes `BriefExecutionDriver { /* fields per cleavage CP-8 */ }` for
the struct shape (step 6 verb, RFC L316). The cleavage CP-8 ratified
Arc-multiplexed `ConnectionManager` as the load-bearing pattern. The council needs to
resolve whether the 6 parameters collapse into `BriefExecutionDriver` struct fields
(constructor injection) or remain as call-site parameters.

- If **struct fields**: `BriefExecutionDriver::new(conn, executor, signing_key, cfg, forge_client)`
  is constructed in `run` and `handle_brief` becomes `&self` method with zero positional
  parameters besides `brief: Brief`. This is the ISP-clean path: callers depend only on
  the driver interface, not on the parameter bundle.
- If **positional parameters**: the current shape is preserved; the `fn handle_brief(conn,
  executor, brief, cfg, signing_key, forge_client)` signature carries all 6 across the
  call boundary every time.

The RFC's step 6 verb at L316 is ambiguous: `/* fields per cleavage CP-8 */` does not
resolve this. Given that `run` already constructs `DaemonAdapters` (moved from `daemon.rs`
to `brief_sequencer.rs`) and the `DaemonAdapters` bundle holds `executor`, `signing_key`,
`forge_client` as Arc-wrapped fields, the natural ISP-clean shape is:

```rust
pub struct BriefExecutionDriver {
    executor: Arc<dyn Executor + Send + Sync + 'static>,
    signing_key: Arc<SigningKey>,
    cfg: Arc<DaemonConfig>,
    forge_client: Arc<dyn ForgeClient + Send + Sync + 'static>,
}
impl BriefExecutionDriver {
    pub async fn handle_brief(
        &self,
        conn: &mut ConnectionManager,
        brief: Brief,
    ) -> Result<VerdictKind> { ... }
}
```

`conn: &mut ConnectionManager` stays as a call-site parameter because it is per-call
mutable state (cleavage CP-8), not a driver-level invariant. `brief: Brief` is obviously
per-call. This collapses 6 positional parameters to 2, making ISP clean for future callers
that need to hold a `BriefExecutionDriver` without knowing its full dependency surface.

**Verdict: AMEND** — RFC step 6 must specify the `BriefExecutionDriver` struct field list
explicitly. The council recommends constructor injection of the 4 Arc-wrapped dependencies
(executor, signing_key, cfg, forge_client) as struct fields, leaving `conn` and `brief` as
call-site parameters. This aligns with `DaemonAdapters`' existing fan-out pattern at
`orchestration.md ## DaemonAdapters` (RFC L197).

### 3. SRP — Cand 3 precondition cluster buried in BriefExecutionDriver

Captain positions on Cand 3 verdict: EXTEND `## BriefExecutionDriver` to absorb
precondition as a sub-section. No new H2.

The precondition cluster (7 items: 3 fns + 1 struct + 2 consts + 1 fn) fires
per-role per-iteration inside the execution loop. It has an independent reason
to change from the execution driver's outer orchestration:

- `BriefExecutionDriver` changes when the per-brief team-walk semantics change (spawn
  ordering, rework loop policy, verdict composition).
- The precondition cluster changes when the `bundle_path` / `requires_bundle_path`
  policy changes — i.e. when intake-gate V2 is designed (brief contract evolution,
  new anchor types). These are different owners: orchestration policy vs. contract-gate
  policy.

The spec-draft (Cand 3, OPTION A vs. B vs. C) already flags the bounded-context ambiguity.
OPTION C (EXTEND BriefExecutionDriver) is the lowest doctrine cost but violates SRP at the
component level: a future change to the precondition gate rule triggers edits to
`brief_execution_driver.rs` for a reason that has nothing to do with team-walk logic.

SOLID position: OPTION B (EXTEND `intake_validation.md` with `## PreconditionGate`) is
the SRP-clean path. The precondition gate IS an intake-adjacent concept — it asks "can this
role run now?" using the brief's contract bundle, which is intake-level information. The
discovery doc explicitly distinguishes it from intake gates by scope (per-role vs.
per-brief) but the mechanism is structurally identical: check a `requires_bundle_path`
predicate, synthesize a skip-finding if not satisfied, emit a typed result.

The Cand 3 spec-draft's "OPTION B may blur bounded context" concern is overcautious:
`intake_validation.md` already owns `IntakePort` (the port abstraction for pre-FSM-spawn
checks) and `ValidateIntakeFull` (the gate chain). Adding `## PreconditionGate` as a
role-scoped extension of the same gate concept does NOT blur the boundary — it extends it
correctly along the "intake gate" axis. The distinction is "per-brief gate" (existing H2s)
vs. "per-role-per-iteration gate" (new H2 PreconditionGate), which is a clear doctrinal
line.

**Verdict: CONTEST** — Captain's Cand 3 OPTION C (no new H2, bury in BriefExecutionDriver)
is an SRP violation. Replace with OPTION B: EXTEND `intake_validation.md` with a new H2
`## PreconditionGate`. Items `PRECONDITION_POLICY_AGENT_ID`, `PRECONDITION_UNSATISFIED_CAUSE`,
`PreconditionSkip`, `partition_by_precondition`, `precondition_runnable`,
`synthesize_precondition_skip`, `build_precondition_skip_finding` move to a new
`precondition_gate.rs` module (co-located with `intake_validation.rs` in the same crate,
parallel to the existing `auth_probe.rs` pattern). This gives the gate an independent
module boundary without requiring a new crate or new spec file.

### 4. OCP — `ChainTriggerEmission` "pattern for new emitters" is broken by step 5

`orchestration.md ## ChainTriggerEmission` at lines 372-385 specifies a binding structural
pattern for new chain-trigger emitters:

> "Future emitters ... MUST follow this pattern:
> 1. Declare `pub const <CHAIN>_TOPOLOGY: &str` in `dispatch_on_landing.rs` alongside
>    `INTENT_INDEXER_TOPOLOGY`.
> 2. Implement `pub async fn emit_<chain>_chain_trigger` in the same file..."
> 3. Call from `daemon::dispatch_brief` alongside the existing emitter.

RFC step 5 moves 5 fns (`collect_chain_paths`, `next_brief_paths`, `load_next_brief`,
`inbound_satisfied`, `downstream_subdag`) to a new `chain_trigger.rs`. These are NOT the
`emit_intent_indexer_chain_trigger` emitter surface — they are the NAVIGATION surface
(DAG walking over `TeamTopology`). The `ChainTriggerEmission` spec H2 covers the emission
pattern (synthesize + XADD); the navigation fns are currently in `daemon.rs` but are
called from `finalize_shipped_team` and `handle_brief`, not from `dispatch_on_landing.rs`.

However, RFC step 5 also EXTENDs `orchestration.md ## ChainTriggerEmission` prose to cite
`chain_trigger.rs` as the owning module. If that extension describes the navigation fns
as part of `ChainTriggerEmission`, it implicitly redefines the H2's bounded context from
"emission pattern" to "emission + navigation". Future emitters reading the spec would
find the H2 ambiguous: do I put my new emitter in `dispatch_on_landing.rs` (per step 1-2
of the existing pattern) or in `chain_trigger.rs` (per the new prose)?

OCP concern: the spec extension must NOT override the `dispatch_on_landing.rs` co-location
invariant for the `emit_*` functions. The navigation fns move to `chain_trigger.rs`;
the emitter fns stay in `dispatch_on_landing.rs`. The `ChainTriggerEmission` H2 extension
prose must preserve the existing "pattern for new emitters" invariant by being explicit:
"navigation helpers (`collect_chain_paths` family) live in `chain_trigger.rs`; the
`emit_intent_indexer_chain_trigger` and all future `emit_*_chain_trigger` fns REMAIN in
`dispatch_on_landing.rs`."

**Verdict: AMEND** — RFC step 5 spec-extension text must explicitly state that the
`emit_*` pattern invariant (const + emitter fn + guard in `dispatch_on_landing.rs`)
is unchanged by this move. The navigation fns' new home in `chain_trigger.rs` is
distinct from the emission fns' home in `dispatch_on_landing.rs`. Without this
clarification, the H2 extension introduces OCP ambiguity for all future chain-trigger
emitter authors.

### 5. CCP — Outcome processing cluster cohesion

Cand 5 cluster: `format_failure_detail` (L1679), `OutcomeProcessing` enum (L1703),
`process_outcomes` (L1750), `ReworkOutcome` enum (L1900), `dispatch_reworks` (L1947),
`resolve_rework_target` (L2899).

CCP validation: do these items share the same domain dependency signature?

- `process_outcomes` consumes `VerdictKind`, `RoleRun`, `OutcomeProcessing` enum, and calls
  `format_failure_detail`. Change triggers: `VerdictKind` variant addition, `RoleRun` shape
  change, iteration semantics change.
- `dispatch_reworks` consumes `ReworkOutcome`, calls `resolve_rework_target` and `dispatch_brief`
  (sequencer concern). Change triggers: rework policy change, `dispatch_brief` signature change.
- `resolve_rework_target` does DAG navigation; change trigger: `TeamTopology` graph shape change.

`dispatch_reworks` calling `dispatch_brief` (a `BriefSequencer` concern) means the outcome
module has an efferent coupling INTO the sequencer module. This is a Stable Dependencies
violation if `outcome_processing.rs` (outcome-bounded, moderately stable) depends on
`brief_sequencer.rs` (orchestration-loop, less stable). The direction is wrong: stable
outcome nouns → less stable sequencer verbs.

SOLID position: the CCP grouping is correct for `OutcomeProcessing` + `process_outcomes`
+ `format_failure_detail` — these share the `VerdictKind` dependency signature. But
`dispatch_reworks` and `resolve_rework_target` have a different change trigger (rework
dispatch policy, DAG navigation) AND an efferent dependency on `dispatch_brief`. They
should be co-located with `BriefExecutionDriver` (which OWNS the rework loop) rather than
in `outcome_processing.rs`. The `ReworkOutcome` enum follows its verbs.

This is a minor amendment, not a blocking contest. The RFC can proceed with `dispatch_reworks`
in `outcome_processing.rs` if the Captain notes the SDP violation and files a follow-up.
But the preferred SDP-clean split is:
- `outcome_processing.rs`: `OutcomeProcessing` enum, `process_outcomes`, `format_failure_detail`.
- `brief_execution_driver.rs`: `ReworkOutcome` enum, `dispatch_reworks`, `resolve_rework_target`.

**Verdict: AMEND** — move `dispatch_reworks` + `ReworkOutcome` + `resolve_rework_target`
to `brief_execution_driver.rs` as helpers of `handle_brief`, NOT to `outcome_processing.rs`.
Outcome spec extension drops the `## ReworkOutcome` H2; `ReworkOutcome` enum is
`BriefExecutionDriver`-internal with `pub(crate)` visibility.

### 6. SAP — `brief_execution_driver.rs` Zone of Pain risk

SAP asks: stable modules should be abstract (trait-heavy); concrete modules should be
unstable. `brief_execution_driver.rs` as proposed is:

- High instability (I ≈ 1): it depends on `ConnectionManager`, `Executor`, `ForgeClient`,
  `TraceWriter`, `VerdictKind`, `DaemonConfig`, `Brief`, plus all the helper clusters it
  absorbs.
- Zero abstraction (A = 0): it exports one concrete `pub struct BriefExecutionDriver` with
  no trait boundary.

D = |A + I - 1| = |0 + 1 - 1| = 0. Zone of Main Sequence — acceptable for a concrete
implementation module. This is NOT a Zone of Pain (D = 0 means it's on the ideal line,
not in pain or uselessness).

However: if the ISP amendment above (struct fields instead of positional parameters) is
not adopted, `brief_execution_driver.rs` has no stable interface at its boundary —
callers (`brief_sequencer.rs`) depend on the concrete fn signature directly. The proposed
constructor injection pattern would raise A modestly by exposing a `new()` constructor
contract; more importantly it isolates the parameter bundle from call sites, reducing the
surface that changes when CP-8 `ConnectionManager` handling evolves.

**Verdict: RATIFY** with the caveat that the ISP amendment (concern #2 above) must be
adopted to prevent future Zone of Pain drift as more helpers are absorbed.

### 7. SDP — dependency direction check

Post-RFC proposed dependency graph (simplified):

```
daemon.rs (thin facade)
  ↓ pub use
brief_sequencer.rs        → permits.rs (mint_permit)
  ↓ spawns                → repo_resolution.rs (resolve_repo_for_brief)
brief_execution_driver.rs → outcome_processing.rs (process_outcomes)
                          → chain_trigger.rs (collect_chain_paths family)
                          → intake_validation.rs (precondition gate, if amended)
                          → dispatch_on_landing.rs (existing)
```

Stability ordering (most stable = leftmost wins):
- `outcome_processing.rs` (outcome nouns = stable): depends on `VerdictKind` (stable). OK.
- `chain_trigger.rs` (DAG navigation = moderately stable): depends on `TeamTopology` (stable). OK.
- `brief_execution_driver.rs` (concrete orchestration loop = unstable): depends on stable
  nouns and moderately stable modules. OK — correct SDP direction.
- `brief_sequencer.rs` (concrete intake loop = unstable): depends on `permits.rs` (stable
  permit nouns) and `repo_resolution.rs` (moderately stable). OK.

ADP check: no cycles in the proposed graph above. `brief_sequencer.rs` spawns
`brief_execution_driver.rs` tasks but does not import it as a module dependency (the spawn
uses the `pub async fn handle_brief` path, not a module reference). No cycle.

SDP violation found in concern #5: `outcome_processing.rs` calling `dispatch_brief`
(sequencer concern). If `dispatch_reworks` stays in `outcome_processing.rs`, the SDP
arrow reversal creates a cycle risk. The amendment in concern #5 resolves this.

**Verdict: RATIFY** subject to amendment in concern #5.

### 8. ADP — Acyclic dependencies check

Proposed module dependency graph has no cycles given the RFC's design. The one latent
cycle risk is `outcome_processing.rs → dispatch_brief → brief_sequencer.rs →
outcome_processing.rs` (concern #5). Resolved by the amendment: move `dispatch_reworks`
to `brief_execution_driver.rs`.

### 9. Captain position on step ordering (RFC open question #1)

Captain proposes: `BriefExecutionDriver` first (step 6), `BriefSequencer` second (step 7).
Rationale: larger body cleared first.

SOLID concurs. From an SDP perspective, `brief_execution_driver.rs` is the leaf of the
dependency graph (no other proposed module depends on it). Extracting the leaf first
reduces the number of import paths that change per step. `brief_sequencer.rs` is the
composition root — it spawns `brief_execution_driver.rs` tasks — so extracting the spawned
module before the spawning module is the correct SDP-respecting order.

**Verdict: RATIFY** on step ordering.

### 10. Captain position on `daemon.rs` thin facade survival (RFC open question #2)

Captain proposes: `daemon.rs` survives as a thin facade with `pub use` re-exports.

SOLID position: correct. Deleting `daemon.rs` and requiring all callers to update import
paths (`orchestrator_runtime::daemon::run` → `orchestrator_runtime::brief_sequencer::...`)
is a larger blast radius than the RFC's scope and creates a parallel-change cascade across
`tests/daemon_test.rs` and `bin/orchestratord.rs`. The thin-facade survival satisfies
REP (the public re-export surface is the granule of reuse; it does not change what callers
release against).

**Verdict: RATIFY** on thin facade survival.

### 11. Roadmap integration edits (RFC `## Roadmap integration`)

Captain proposes two roadmap edits landing WITH step 1: update Hot spots + add P1 bullet.

SOLID position: from a component principles standpoint, embedding roadmap doctrine in the
same PR as `mint_permit` → `permits.rs` is an SRP concern for the PR, not the codebase.
It is not a SOLID violation of any module in the codebase. The `CLAUDE.md ## Captain mode`
permits doctrine edits in the agentry repo; this is in-scope.

One note: the P1 bullet reads "Prerequisite for P2 (Composer / officer roster /
ops-dispatcher) so new dispatch concerns have a defined home other than daemon.rs." This
is a load-bearing claim — it implies P2 work cannot start until this RFC's full 8 steps
land. If that is not strictly true (P2 could add to `BriefSequencer` even while it is
still a marker), the prerequisite wording overstates the dependency and risks blocking P2
unnecessarily. Recommend softening to "reduces blast radius of P2 dispatch changes by
giving dispatch concerns a defined home."

**Verdict: AMEND** — soften the prerequisite language in the P1 bullet from hard
prerequisite to risk-reduction rationale.

---

## Open questions for round 2

1. **Precondition module boundary**: if the council adopts the SOLID amendment (OPTION B:
   `precondition_gate.rs` as a sibling of `auth_probe.rs`), does it need its own spec H2
   `## PreconditionGate` in `intake_validation.md`, or does the existing `## ValidateIntakeFull`
   behavior anchor prose absorb it as a sub-section? SOLID position: own H2, because the
   precondition gate fires at a different lifecycle point (per-role per-iteration, not
   per-brief at accept-time) and will have independent test surface.

2. **`BriefExecutionDriver` struct field list**: step 6 verb `/* fields per cleavage CP-8 */`
   is underspecified. The DDD and clean-arch lenses may have views on which dependencies
   become struct fields vs. call-site parameters. This needs explicit council alignment before
   step 6a brief authoring.

3. **`dispatch_reworks` caller location**: if the amendment in concern #5 is adopted (move
   `dispatch_reworks` to `brief_execution_driver.rs`), what is the call site inside
   `handle_brief`? The fn currently at L1947 is called from inside the outer `'outer: loop`
   body. As a method `self.dispatch_reworks(conn, reworks)` the call site is clean. Confirm.

4. **`materialize_for_brief` placement** (RFC open question #3): Captain proposes
   `brief_sequencer.rs`. SOLID is neutral — `materialize_for_brief` has no independent
   change trigger from the sequencer's dispatch path (`dispatch_brief` calls it). Co-location
   with `BriefSequencer` is CCP-compliant. RATIFY Captain's position.

---

## Recommended changes to RFC v1

| # | Section | Change |
|---|---------|--------|
| A | Captain Cand 3 position | CONTEST: replace OPTION C with OPTION B. Move precondition cluster to `precondition_gate.rs` + EXTEND `intake_validation.md ## PreconditionGate`. |
| B | Step 5 spec-extension prose | AMEND: explicitly preserve the `dispatch_on_landing.rs` co-location invariant for `emit_*` fns. Navigation fns → `chain_trigger.rs`; emitter fns → `dispatch_on_landing.rs` (unchanged). |
| C | Step 6 BriefExecutionDriver struct | AMEND: specify struct field list explicitly. Recommend constructor injection of executor, signing_key, cfg, forge_client as struct fields; conn and brief as call-site parameters. |
| D | Cand 5 `dispatch_reworks` placement | AMEND: move `dispatch_reworks` + `ReworkOutcome` + `resolve_rework_target` to `brief_execution_driver.rs`. Drop `## ReworkOutcome` H2 from `outcome.md`; make enum `pub(crate)`. |
| E | Issues to file | ADD: "refactor(brief-sequencer): sub-split XREAD intake loop from dispatch coordinator" per SRP finding on `brief_sequencer.rs`. |
| F | Issues to file | ADD: "fix(brief-execution-driver): replace critical `.expect()` in `overrides_from_messages` loop (L1053)" — this is a severity-critical unwrap in a production loop that travels with the body relocation. |
| G | Roadmap P1 bullet | AMEND: soften prerequisite language from hard dependency to risk-reduction rationale. |

