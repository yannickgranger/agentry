# Clean Architecture lens — round 1 verdict
# RFC: docs/rfc/RFC-daemon-marker-promotion.md
# Authored: 2026-05-26

## Independent discovery findings

**Port surface verified via source read** (cfdb regex syntax incompatible with the available query interface; source reads used instead).

11 trait declarations confirmed in `crates/orchestrator-runtime/src/`:

| Port | File | Line |
|------|------|------|
| `DolEmitPort` | `orchestration_ports.rs` | 120 |
| `DolRecordPort` | `orchestration_ports.rs` | 153 |
| `EventSource` | `lifecycle_ports.rs` | 67 |
| `StateProjector` | `lifecycle_ports.rs` | 80 |
| `TraceReader` | `lifecycle_ports.rs` | 100 |
| `TraceWriter` | `lifecycle_ports.rs` | 142 |
| `BriefInventory` | `reaper_ports.rs` | 116 |
| `ReaperSink` | `reaper_ports.rs` | 187 |
| `Spawner` | `spawner.rs` | 106 |
| `Executor` | `executor.rs` | 21 |
| `IntakePort` | `intake_validation.rs` | 231 |

These 11 ports are pure: their method signatures contain only `orchestrator_types` domain types, `orchestrator_infra::Result`, and async-trait mechanics. No `ConnectionManager`, no `reqwest::Client`, no `redis::*` appear in any trait method signature. Port purity is fully preserved from the cleavage RFC.

**`&mut ConnectionManager` callsite audit:**

20 callsites confirmed across `daemon.rs` (discovery doc §`&mut ConnectionManager` signature surface). These are all either struct fields (`DaemonContext.conn`, `DispatchContext.conn`, `DispatchContext.conn_for_verdict_emit`) or fn parameters for private helpers. None appear in `pub trait` method signatures — the violation surface is internal, not exported across the port boundary.

**Composition root verified:** `bin/orchestratord.rs:52-70`. The root constructs all concrete adapters (`LocalPodmanExecutor`, `RedisInventory`, `RedisReaperSink`, `reqwest::Client`, signing/verifying keys), bundles them into `DaemonAdapters`, and hands the bundle to `daemon::run`. The library crate never constructs concrete infra adapters. This is the cleavage RFC's composition-root win and it holds at current develop tip 60bc183.

**Key infra reach-through identified — not named by RFC:**

`daemon.rs:66`: `use orchestrator_infra::{redis_io, Error, Result};` — the library module imports directly from `orchestrator_infra`. This means `daemon.rs` (and therefore `brief_sequencer.rs` and `brief_execution_driver.rs` after promotion) is in the application ring but holds a direct import of an outer-layer crate (`orchestrator_infra`). This is the pre-existing `Arc-multiplexed ConnectionManager` pattern (cleavage CP-8). The RFC explicitly preserves it. From a strict Hexagonal lens, `orchestrator_infra::Result` leaking into the library's internal type aliases is a minor, accepted violation — the important invariant (no infra type in port trait signatures) holds.

**`RedisTraceReader` inline construction confirmed at two sites:**

`daemon.rs:2277` — `RedisTraceReader::new(conn.clone())` inside `handle_brief`.
`daemon.rs:2606` — `RedisTraceReader::new(conn.clone())` inside `finalize_shipped_team`.

These are inner helper calls within functions that are moving to `brief_execution_driver.rs`. After promotion, both construction sites will live inside `brief_execution_driver.rs`. The cleavage RFC step 6 explicitly chose inline construction over signature threading; that choice carries forward. The RFC does not address this carry-forward explicitly.

**`IntakePort` adapter back-references `daemon::emit_intake_reject` and `daemon::emit_brief_rejected`:**

`intake_validation.rs:287-303` — `RedisIntakeAdapter`'s `emit_intake_reject` and `emit_brief_rejected` impl methods call `crate::daemon::emit_intake_reject` and `crate::daemon::emit_brief_rejected` respectively. This is a circular intra-crate dependency: `intake_validation.rs` depends on `daemon.rs` functions in its adapter impl. When RFC step 2 moves those two fns to `intake_validation.rs`, this circular dependency resolves. However, the RFC does not acknowledge this cycle exists today or why step 2 breaks it.

---

## Position on Captain RFC v1

### Cand 1 — `BriefSequencer` body relocation: RATIFY with one AMEND

**RATIFY:** Single-module `brief_sequencer.rs` is correct. The functional clusters (boot wiring, dispatch, permits, repo resolution) all serve the single-ingress responsibility. Sub-splitting in this RFC would create modules without spec anchors.

**AMEND — `materialize_for_brief` placement (RFC step 7, open question 3):** Captain places `materialize_for_brief` in `brief_sequencer.rs`. From clean-arch: `materialize_for_brief` at `daemon.rs:379` performs a filesystem + git operation (via `tokio::task::spawn_blocking` at `daemon.rs:424`) and accesses `cfg.materialization.resolve_cache_root`. This is infrastructure work — it belongs behind a port or at minimum in a module whose name screams "infra" (`workspace.rs` at 15KB already exists and owns `BriefWorkspace`). Placing it in `brief_sequencer.rs` means the "sequencer" module contains an infra reach-through. Preferred placement: `workspace.rs` under `brief_workspace.md`, or behind a `MaterializationPort` trait. The candidate spec doc (Cand 1 open question, last paragraph) already names this tension and leaves it open. Captain's `brief_sequencer.rs` placement is the path of least resistance, not the architecturally clean path. This should be AMENDED to require `materialize_for_brief` move to `workspace.rs`.

**RATIFY — `DaemonContext` name retention:** `orchestration.md ## DaemonAdapters` prose names `DaemonContext` (discovery doc §Spec ownership map, line citing `daemon.rs:147` `DaemonAdapters` → `orchestration.md:41`). Renaming invalidates that reference.

**RATIFY — `mint_permit` moves to `permits.rs`:** Verb-noun co-location. `mint_permit` is a pure construction fn (`daemon.rs:2912`) with no Redis I/O; it creates a `WorkPermit` from domain types. Moving it to `permit.rs` is correct.

### Cand 2 — `BriefExecutionDriver` body relocation: RATIFY with one AMEND

**RATIFY — `setup_brief` as method on `BriefExecutionDriver`:** `setup_brief` (`daemon.rs:2087`) returns `BriefSetup` consumed exactly once at `daemon.rs:2174` inside `handle_brief`. It is not called from any other site. Making it a method is the right structural grouping.

**RATIFY — `_verifying_key` removal:** The dead parameter is documented at `daemon.rs:2165-2167`. Anti-dead-artifact invariant #4 explicitly covers this. Removing it in the same slice is correct.

**AMEND — `RedisTraceReader` inline construction carry-forward:** The RFC's step 6 verb list moves the `handle_brief` body to `brief_execution_driver.rs` but does not name the two `RedisTraceReader::new(conn.clone())` inline construction sites (`daemon.rs:2277`, `daemon.rs:2606`). After promotion these live inside `brief_execution_driver.rs`. A method that constructs an infra adapter inline (`RedisTraceReader`) is an application-layer fn reaching into the adapter layer without port mediation. The cleavage RFC step 6 made this an explicit choice (cited at `daemon.rs:1076-1078`). This RFC should either: (a) acknowledge this carry-forward in the inherited-bugs section, or (b) thread `&mut impl TraceReader` through `handle_brief` as a port parameter. Option (b) is architecturally cleaner but outside the marker-promotion scope. At minimum the RFC must name the carry-forward so it does not appear as a discovery gap in the dry-run phase.

### Cand 3 — Precondition cluster: AMEND

**AMEND — OPTION C (EXTEND BriefExecutionDriver) is architecturally correct but spec-documentation is insufficient.** The precondition gate (`partition_by_precondition`, `PreconditionSkip`, `PRECONDITION_POLICY_AGENT_ID`, `PRECONDITION_UNSATISFIED_CAUSE`) is a role-scoped gate fired inside the execution loop. It is a distinct bounded concern — a gating policy — that happens to live inside `BriefExecutionDriver`. OPTION C (absorb as sub-section) is acceptable if the sub-section's prose makes the boundary explicit: "precondition gates fire per-role per-iteration; they are distinct from brief-scoped intake gates." Without this prose the H2 extension buries a distinct policy concept without a visible boundary.

The alternative concern about OPTION B (EXTEND `intake_validation.md`) is well-founded: intake gates fire once at brief acceptance; precondition gates fire per-role per-iteration. Different lifecycles, different ownership. OPTION B would blur the bounded context. Captain's OPTION C is correct; the AMEND is to require explicit sub-section prose that names the per-role-per-iteration distinctness.

### Cand 4 — `fsm_settled` cluster: RATIFY with observation

**RATIFY — OPTION A (EXTEND `## BriefExecutionDriver`):** The `await_fsm_settled` + `fsm_settled` pair is called only from inside `handle_brief`'s outer loop (`daemon.rs:2198`-region). It is a coordination helper tightly coupled to the execution loop. Folding it under `## BriefExecutionDriver` is correct.

**Observation — park-and-poll loop:** The RFC correctly scopes the F6 park-and-poll fix as out-of-scope and files a follow-up issue. From clean-arch: this is the right call. The polling loop (`daemon.rs:1440-1505`) is an implementation detail of the settled barrier; the port-first fix (via `EventSource` or a new `SettledSignal` port) is a separate architectural concern that should not block the body relocation.

**RATIFY — `AWAIT_FSM_SETTLED_*` consts move with body:** These are body-private tuning constants. Moving them to `brief_execution_driver.rs` is correct.

### Cand 5 — Outcome processing cluster: RATIFY

**RATIFY — OPTION A (EXTEND `outcome.md` with `## OutcomeProcessing` and `## ReworkOutcome`):** Verb-noun co-location. `OutcomeProcessing` and `ReworkOutcome` enums are the verb machinery's return types; they belong with `Verdict` and `VerdictKind`. `outcome.md` at 2.3K can absorb without context dilution.

**RATIFY — `format_failure_detail` moves with cluster:** It is a private helper consumed only by `process_outcomes`. Co-location is correct.

**RATIFY — `resolve_rework_target` moves with outcome-processing, not chain-trigger:** `resolve_rework_target` (`daemon.rs:2899`) is called only from `dispatch_reworks` (`daemon.rs:1947`). Its domain question ("which role does this rework rewind to?") is rework-specific, not chain-trigger-specific. Separating it from `chain_trigger.rs` is correct.

### Cand 6 — Team-terminal cluster: AMEND

**AMEND — `backfill_body_key` placement decision requires verification before ratification.** Captain places `backfill_body_key` (`daemon.rs:2698`) in `intake_validation.rs` because it "fires from inside intake-Accept return path." However, the call site is inside `daemon::run`'s intake loop after `validate_intake_full` returns `Accept` — the brief has already passed intake. `backfill_body_key` mutates the brief's body key in Redis, which is a post-acceptance operation. From clean-arch, this is closer to a brief-setup operation than an intake-validation operation. Placing it in `intake_validation.rs` alongside the reject emitters blurs the bounded context: intake gates decide accept/reject; backfill is a post-accept mutation. Recommended placement: `brief_sequencer.rs` (as a boot-of-brief step) or a separate `brief_setup.rs` helper. The RFC should verify the exact call chain for `backfill_body_key` before assigning it to `intake_validation.rs`.

**RATIFY — defer `lifecycle_driver::close_team_brief`:** The cleavage RFC L494-503 anticipated this consolidation; pulling it into the marker-promotion scope inflates beyond body relocation. Filing a follow-up issue is correct.

### Cand 7 — Intake reject emission: RATIFY with observation

**RATIFY — MOVE `emit_brief_rejected` + `emit_intake_reject` to `intake_validation.rs`:** These fns are part of the intake-validation bounded context. The discovery finding (§ independent findings above) that `intake_validation.rs:287-303` already calls `crate::daemon::emit_intake_reject` and `crate::daemon::emit_brief_rejected` confirms this move eliminates the intra-crate circular dependency. The RFC should name this resolution explicitly.

**Observation — confirm cleavage step 8 did not already move these:** Candidate spec doc (Cand 7 open question 1) asks whether `febc742` already moved them. This must be verified before step 2 is dispatched. If they were already moved, step 2 is a no-op with a wrong verb list.

### Cand 8 — Chain-trigger cluster: RATIFY

**RATIFY — CREATE `chain_trigger.rs` as a new module:** The chain-trigger cluster (`collect_chain_paths`, `next_brief_paths`, `load_next_brief`, `inbound_satisfied`, `downstream_subdag`) dispatches next-briefs based on `next_brief_refs` in the brief payload. This is a distinct bounded concern from `dispatch_on_landing.rs`'s meta-verdict composition. Both fire at terminal time but answer different questions: "what verdict does this team produce?" vs. "what brief runs next?" Co-locating them in `dispatch_on_landing.rs` would create a dual-responsibility module. CREATE is justified here because no existing spec H2 covers chain dispatching and the concept is non-trivially distinct from the DOL composition surface.

**RATIFY — EXTEND `## ChainTriggerEmission`:** The H2 already exists in `orchestration.md`; EXTEND is the correct verb, not CREATE.

### Cand 9 — Repo/forge resolution: AMEND

**AMEND — OPTION C (stay co-located with `BriefSequencer`) is architecturally cleaner than OPTION A (EXTEND `target_repo.md`).** The functions `resolve_repo_for_brief` (`daemon.rs:2945`), `fetch_brief_profile` (`daemon.rs:2999`), and `forge_url` (`daemon.rs:3083`) perform Redis reads and HTTP requests (`reqwest::Client`). `resolve_repo_for_brief` takes `conn: &mut ConnectionManager` directly. These are infra-touching operations; their natural boundary is inside `brief_sequencer.rs` as dispatch-time helpers, not an extension of the domain noun spec `target_repo.md`. EXTENDING `target_repo.md` with infra-touching verbs risks blurring the noun spec's domain focus with adapter concerns. Captain's OPTION A rationale ("verb-noun co-location") is correct as a DDD principle but misapplied when the verbs are infra-dependent: a noun spec should describe what the type IS, not HOW it is fetched over HTTP. Recommend OPTION C: stay in `brief_sequencer.rs` as sequencer-internal helpers, with no new H2 in `target_repo.md`. A `## ResolveRepoForBrief` H2 in `target_repo.md` whose anchor points at a fn that takes `&mut ConnectionManager` is a port-purity violation at the spec level.

### Cand 10 — `DaemonContext` / `DispatchContext` disposition: RATIFY

**RATIFY — `DaemonContext` moves to `brief_sequencer.rs`, keeps name:** Covered under Cand 1.

**RATIFY — `DispatchContext` moves to `brief_sequencer.rs`:** `DispatchContext` (`daemon.rs:529`) carries the per-brief connection pair (`conn`, `conn_for_verdict_emit`). It is consumed exclusively by `dispatch_brief` (`daemon.rs:593`) which is also moving to `brief_sequencer.rs`. Co-location is correct.

---

## Clean-arch-specific concerns

### 1. Hexagonal layer integrity: PRESERVED

The marker promotion is a body-relocation RFC. It does not introduce new port traits and does not move items across layer boundaries — items stay in the application ring (`orchestrator-runtime` library) and move between modules within that ring. The port-driven inversion established by the cleavage RFC is preserved. No new direct infra reach-throughs are introduced. Existing ones (`ConnectionManager` in 20 callsites, `redis_io` import at `daemon.rs:66`) carry forward unchanged and are covered by the cleavage CP-8 ratification.

### 2. Dependency direction — `brief_sequencer.rs` and `brief_execution_driver.rs`

After promotion, both new modules will import `orchestrator_infra::{redis_io, Error, Result}` (currently at `daemon.rs:66`). This import is a known, ratified violation under CP-8. The RFC correctly preserves it. No new infra imports are added by the promotion itself.

The important question — do the promoted modules depend on each other? After promotion, `brief_sequencer.rs` calls `brief_execution_driver::BriefExecutionDriver::handle_brief` from inside `dispatch_brief`. This creates a directed import: `brief_sequencer` → `brief_execution_driver`. From the call chain (`run` → `dispatch_brief` → `handle_brief`), the sequencer is the upstream caller and the execution driver is the downstream callee. The dependency points in the correct direction (orchestration calls execution). This is architecturally sound.

### 3. Composition root

`bin/orchestratord.rs` calls `daemon::run` at `orchestratord.rs:65`. After step 7, `daemon::run` will be re-exported via `pub use` from the thin facade `daemon.rs`. The composition root call site does not change. The re-export chain (`daemon.rs:pub use brief_sequencer::BriefSequencer::run as run`) is the RFC's step 7 bridge. This is correctly structured: the composition root does not need to know about the internal module split.

The concern is whether `pub use` re-exports in `daemon.rs` (after step 8's facade collapse) keep `bin/orchestratord.rs:7` (`use orchestrator_runtime::daemon`) valid. The RFC step 8 explicitly preserves these re-exports. RATIFY.

### 4. Port purity — `&mut ConnectionManager` in promoted modules

The RFC explicitly preserves 20 `ConnectionManager` callsites under CP-8. From strict Hexagonal: this means `brief_execution_driver.rs` will contain fns that pass `&mut ConnectionManager` through their signatures — notably `handle_brief` itself at `daemon.rs:2160`. `handle_brief` takes `conn: &mut ConnectionManager` as its first parameter. After promotion, this becomes a method on `BriefExecutionDriver` — but the infra type in the public method signature remains.

This is a substantive architectural concern. The cleavage council named this the Zone of Pain (D=0.75, A=0.0 for `orchestrator-infra`). The marker promotion moves the body but does not shrink the infra surface in the application ring. From clean-arch: this is the correct sequencing (body relocation before port extraction) but the RFC should acknowledge that after promotion, `BriefExecutionDriver::handle_brief` will carry a `conn: &mut ConnectionManager` method parameter, which means the type is still not behind its own port for the execution path. This is a documented deferral, not a new violation — but it should be named in the RFC's non-goals or inherited-bugs section.

### 5. Screaming architecture

After promotion, the crate has:
- `brief_sequencer.rs` — screams "the single-ingress sequence responsibility"
- `brief_execution_driver.rs` — screams "per-brief team-orchestration"
- `outcome_processing.rs` — screams "verdict processing"
- `chain_trigger.rs` — screams "chain dispatch"
- `repo_resolution.rs` (RFC OPTION A) — if created, screams "resolution"

The screaming assessment is positive for `brief_sequencer.rs`, `brief_execution_driver.rs`, `outcome_processing.rs`, and `chain_trigger.rs`. `daemon.rs` after step 8 is a thin facade — it no longer screams anything meaningful. The RFC open question about whether `daemon.rs` should be deleted is architecturally relevant: a module named `daemon` that contains only `pub use` re-exports misleads readers about where the logic lives. Deleting it and re-exporting directly from `lib.rs` is the architecturally cleaner path.

### 6. `materialize_for_brief` placement

`daemon.rs:379-480` — `materialize_for_brief` performs filesystem + git subprocess work inside `tokio::task::spawn_blocking` at `daemon.rs:424`. This is infrastructure work. Placing it in `brief_sequencer.rs` means the "sequencer" module contains infra orchestration. The architecturally clean placement is `workspace.rs`, which already owns `BriefWorkspace` and `sweep_orphan_branches`. The `workspace.rs` public surface includes `BriefWorkspace::allocate_at` (`workspace.rs:399`). `materialize_for_brief` is a higher-level orchestration of workspace allocation + cfdb extraction; it fits `workspace.rs` without context dilution.

### 7. Step ordering (RFC open question 1)

RFC open question: should steps 6 and 7 swap? Captain position: handle_brief first.

From dependency-direction standpoint: `run` calls `dispatch_brief` calls `handle_brief`. The downstream fn (`handle_brief`) moves first (step 6); the upstream fn (`run`) moves second (step 7). After step 6, `daemon.rs` still contains `run` and `dispatch_brief`, both of which call into `brief_execution_driver::BriefExecutionDriver::handle_brief`. This creates a cross-module call from `daemon.rs` to `brief_execution_driver.rs` that exists for exactly one PR before step 7 cleans it up. This is clean: no orphan references, no circular deps, and the module boundary is explicit for reviewers.

RATIFY — handle_brief first (step 6 before step 7) is correct from a dependency-direction standpoint.

### 8. Anti-dead-artifact invariants coverage

Invariant #4: "Every new pub item has a same-PR caller." The promoted `BriefExecutionDriver` struct has `bin/orchestratord.rs` (via the re-export chain) as its caller — satisfied trivially via the facade. The methods on it (`handle_brief`, `setup_brief`) also have callers in the same PR via `dispatch_brief`. Satisfied.

One gap: the RFC step 6 verb list includes "UPDATE the public `handle_brief` re-export at top of `daemon.rs` (`pub use`)." This re-export makes `daemon::handle_brief` resolve to `brief_execution_driver::BriefExecutionDriver::handle_brief`. But `pub use` for an associated method (not a free fn) is not valid Rust syntax — you cannot `pub use Type::method`. The RFC must instead re-export the type itself (`pub use brief_execution_driver::BriefExecutionDriver;`) and let callers call `BriefExecutionDriver::handle_brief(...)`. This is a concrete mechanical error in the RFC verb list that must be corrected before dispatch.

---

## Open questions for round 2

1. **`materialize_for_brief` destination:** AMEND requires it move to `workspace.rs`. DDD and SOLID lenses should weigh in on whether workspace.rs is the correct bounded-context home.

2. **`backfill_body_key` destination:** Is it intake-bounded (OPTION A, Captain position) or brief-setup-bounded (OPTION B, this lens)? The call chain verification (from `daemon::run`'s intake loop after Accept return) should settle this.

3. **`pub use` re-export for `handle_brief`:** The RFC verb list at step 6 proposes `pub use` for an associated method. This is not valid Rust. The RFC must revise to re-export the type or expose a free-fn wrapper. Council should determine the correct form.

4. **`repo_resolution.rs` H2 in `target_repo.md`:** If `resolve_repo_for_brief` takes `conn: &mut ConnectionManager`, anchoring it in a domain noun spec (`target_repo.md`) is a port-purity violation at the spec level. The dry-run agents should test whether `graph-specs check` catches this.

5. **`daemon.rs` survival or deletion:** Captain position (survives as thin facade) is pragmatic. The architecturally cleaner path (delete; `lib.rs` re-exports directly) is worth the DDD lens's view on bounded-context naming.

6. **`RedisTraceReader` inline construction carry-forward:** Two sites in `handle_brief` (`daemon.rs:2277`, `daemon.rs:2606`) construct infra adapters inline. After promotion these live in `brief_execution_driver.rs`. The RFC should either name this as a deferred port-threading opportunity or schedule it for a follow-up issue.

---

## Recommended changes to RFC v1

1. **REQUIRED — Fix `pub use` verb for `handle_brief` re-export (step 6):** `pub use BriefExecutionDriver::handle_brief` is not valid Rust. Change to `pub use brief_execution_driver::BriefExecutionDriver;` or expose a free-fn façade.

2. **REQUIRED — `materialize_for_brief` moves to `workspace.rs`, not `brief_sequencer.rs`:** The fn performs infra work (filesystem + git subprocess). It belongs in the module that already owns workspace concerns. Add a verb in step 7: `MOVE daemon.rs:379 materialize_for_brief → workspace.rs`.

3. **REQUIRED — Verify `backfill_body_key` call chain before assigning to `intake_validation.rs`:** If it fires post-Accept (not inside the intake gate chain), it is not an intake-validation concern. This should be verified and the destination re-evaluated.

4. **REQUIRED — Acknowledge `RedisTraceReader` inline construction carry-forward:** Add to RFC §Inherited bugs: "`handle_brief` constructs `RedisTraceReader` inline at two sites (`daemon.rs:2277`, `daemon.rs:2606`); after promotion these live in `brief_execution_driver.rs`. Threading `&mut impl TraceReader` through `handle_brief` as a port parameter is the architecturally clean fix; filed as a follow-up."

5. **RECOMMENDED — Cand 9 OPTION C over OPTION A:** Keep `resolve_repo_for_brief`, `fetch_brief_profile`, `forge_url` in `brief_sequencer.rs` as sequencer-internal helpers. Do NOT add `## ResolveRepoForBrief` to `target_repo.md` — a domain noun spec should not anchor an infra-touching verb fn. If a separate H2 is desired, it belongs in a spec that explicitly covers the adapter-layer: `orchestration.md` extension or a new `repo_resolution.md`.

6. **RECOMMENDED — Add prose to Cand 3 sub-section:** OPTION C (absorb precondition under `## BriefExecutionDriver`) requires a sub-section prose sentence that names the per-role-per-iteration distinctness from brief-scoped intake gates.

7. **RECOMMENDED — Name intra-crate circular dependency resolution in step 2:** `intake_validation.rs:287-303` calls back into `crate::daemon::emit_intake_reject` / `emit_brief_rejected`. Step 2's MOVE resolves this circular dependency. The RFC should name this resolution explicitly so reviewers understand why the move is load-bearing.

8. **RECOMMENDED — Confirm cleavage step 8 did not already move `emit_brief_rejected` / `emit_intake_reject`:** Verify via `git log -p febc742` before dispatching step 2.
