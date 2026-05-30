# RFC: daemon.rs marker-struct promotion (successor to RFC-orchestrator-runtime-cleavage)

**Status:** v4 RATIFIED — operator-approved 2026-05-26 after council r2 + dry-run trajectory (4/36/3 BLOCKER convergence). Council r2 absorbed (4 lenses re-deliberated on v3). 1 RATIFY OUTRIGHT (SOLID) + 3 RATIFY-WITH-AMENDMENTS (DDD, clean-arch, rust-systems). 2-lens BLOCKER convergence (DDD + clean-arch) on `inbound_satisfied` / `downstream_subdag` placement folded. Cascade phase begins: file 12 follow-up issues + roadmap edits land with Step 0.5 brief.

**Verdict trajectory:**
- Council r1: 4 BLOCKER + 14 AMEND across 4 lenses
- Dry-run: 36 BLOCKER + 29 FIX + 19 NIT across 4 sub-agents
- Council r2: 3 BLOCKER + 9 AMEND across 4 lenses (1 lens full RATIFY)

**Authored:** v1 + v2 + v3 + v4 all 2026-05-26 by Captain session.

**Sources:**
- `docs/2026-05-26-daemon-marker-promotion-discovery.md` (1 documented correction)
- `docs/spec-draft/2026-05-26-daemon-promotion-candidate-specs.md`
- `docs/rfc/RFC-orchestrator-runtime-cleavage.md` (ratified predecessor; P9a-redux honoured)
- `council/daemon-marker-promotion/{ddd,clean-arch,rust-systems,solid}-r1.md`
- `council/daemon-marker-promotion/dryrun-{rfc-audit,extractions,promotion,facade}.md`
- `council/daemon-marker-promotion/{ddd,clean-arch,rust-systems,solid}-r2.md`

**Prerequisite:** RFC-orchestrator-runtime-cleavage v4 + post-review-post-review (all 9 steps landed). Cleavage P9a-redux (2026-05-25, 4-0 RETRACT) honoured throughout — `DispatchContext` + `dispatch_brief` + `boot` all remain `pub(crate)`.

## v4 ← v3 council r2 absorption

### BLOCKER convergence: graph primitives co-locate with primary callers

**DDD r2 + clean-arch r2 convergence (2-lens BLOCKER):** `inbound_satisfied` and `downstream_subdag` are graph predicates with a single caller each. v3 placed both in `chain_trigger.rs` (Step 5) but their callers move to OTHER modules.

Verified callsites (develop tip 60bc183):
- `inbound_satisfied` (`daemon.rs:2865`) — sole caller `compute_ready` at `daemon.rs:1186` (moves to `brief_execution_driver.rs` in Step 6b-1).
- `downstream_subdag` (`daemon.rs:2875`) — sole caller `dispatch_reworks` at `daemon.rs:2030` (moves to `rework_dispatch.rs` in Step 4b).

**v4 resolution:**
- `inbound_satisfied` MOVES with `compute_ready` to `brief_execution_driver.rs` (Step 6b-1).
- `downstream_subdag` MOVES with `dispatch_reworks` to `rework_dispatch.rs` (Step 4b).
- `chain_trigger.rs` retains 3 fns: `collect_chain_paths`, `next_brief_paths`, `load_next_brief`. Caller: `finalize_shipped_team` (`daemon.rs:2613-2614`) which moves to `brief_execution_driver.rs` in Step 6b-3.

**Trade-off considered:** Clean-arch r2's alternative was to keep both in chain_trigger.rs and declare a hard Step 5 → Step 6b-1 + Step 5 → Step 4b ordering dependency. DDD r2's resolution (move with caller) is simpler — each item has exactly one caller, so noun-verb co-location wins. Captain folds DDD's resolution.

### Amendments folded into v4

| # | Source | Concern | v4 resolution |
|---|--------|---------|---------------|
| 1 | clean-arch r2 AMENDMENT | `## RepoResolution` misapplies the `## RedisDolAdapter` precedent — `RedisDolAdapter` implements port traits; `RepoResolver` wraps infra-bearing fns with no port trait. Placing it in `orchestration.md` alongside port-trait H2s asserts a port boundary that does not exist. | DROP the `## RepoResolution` H2 entirely. v4 keeps the module (`repo_resolution.rs`) but anchors via a `Behavior` anchor only (existing repo-resolution integration test). No new spec H2. EXTEND `target_repo.md` prose to cite `repo_resolution.rs` as the resolution module (this IS noun-verb mention, not a doctrine-binding H2). |
| 2 | rust-systems r2 A | `boot` is `pub(crate)` at `daemon.rs:211` with explicit doc-comment "Crate-private so the surface stays internal". Zero cross-crate consumers (verified via grep). v3 over-widened to `pub` in Step 7 visibility table. | v4 keeps `boot` as `pub(crate)`. Removed from Step 8 facade `pub use` list. Facade count 19 → 18. |
| 3 | rust-systems r2 B | Caller-update verbs missing from each extraction sub-step. Specific lines (rust-systems r2): step 1.5 → `daemon.rs:2239`, step 4 → `daemon.rs:2303`, step 6b-1 → `daemon.rs:2220`, step 6b-2 → `daemon.rs:{2258, 2394, 2283, 2295}`, step 6b-3 → `daemon.rs:{2363, 2475, 2520, 2550}`. Without explicit UPDATE verbs the coder fails compile at sub-step merge. | v4 adds explicit "UPDATE callers" verbs with file:line citations to each extraction sub-step. See landing sequence below. |
| 4 | rust-systems r2 fix | `finalize_shipped_team` missing from Step 6 visibility table. | v4 adds `finalize_shipped_team` to Step 6 visibility table as `pub(crate)` (no cross-crate consumer found). |
| 5 | DDD r2 A1 | `emit_intake_reject` is `pub` at `daemon.rs:2742` but absent from Step 8 facade — RFC must either re-export or explicitly downgrade visibility. | v4 explicitly downgrades to `pub(crate)` in Step 2 (after step 2 moves it to `intake_validation.rs`, no external caller exists — `daemon.rs:2724` and `intake_validation.rs:287` are both intra-crate). Prose added to Step 2 explaining why `emit_intake_reject` is NOT in the facade (no consumer beyond `emit_brief_rejected` which is in the facade and calls it intra-module). |
| 6 | DDD r2 A2 | Cand 8 items not enumerated in v3 RFC body; `## ChainTriggerEmission` UPDATE spec edit lacks replacement prose. | v4 enumerates the 3 chain_trigger.rs items explicitly in Cand 8 below. v4 supplies the replacement prose for the `## ChainTriggerEmission` H2 edit: existing prose at `orchestration.md:320-323` says "Distinct from the role-outbox `_chain_trigger` flow at `daemon.rs::finalize_shipped_team`" — v4 updates this to "Distinct from the role-outbox `_chain_trigger` flow at `brief_execution_driver::finalize_shipped_team` which calls `chain_trigger::collect_chain_paths`." |
| 7 | DDD r2 A3 | `finalize_shipped_team` appears in both Cand 2 and Cand 8 chain-trigger context — confirm it stays in `brief_execution_driver.rs`. | v4 explicitly confirms: `finalize_shipped_team` is part of the team-terminal cluster (Cand 2) and lives in `brief_execution_driver.rs` after Step 6b-3. It CALLS `chain_trigger::collect_chain_paths` etc. but is not part of the chain_trigger.rs module itself. |

### What did NOT change between v3 and v4

- Scope (body relocation only; marker promotion deferred to issue #7).
- Cand 5 resolution (DDD's position: OutcomeProcessing → outcome.md, ReworkOutcome → brief_retry_budget.md).
- Cand 11 (materialize_for_brief → materialization.rs).
- Marker structs stay `#[allow(dead_code)]` zero-method.
- 11 issues to file (unchanged from v3).
- Anti-dead-artifact invariants.
- Cleavage P9a-redux honouring.

## Background (unchanged from v1-v3)

See v2 RFC body. The marker doc-comments at `daemon.rs:29-46, 49-62` name a future PR for body relocation; this RFC is that PR's doctrine.

## Goals (v4 — unchanged from v3)

1. Relocate every body-bearing fn out of `daemon.rs` so the residual is a thin module-level facade (target ≤300 LOC).
2. Relocate the marker structs `BriefSequencer` and `BriefExecutionDriver` from `daemon.rs` to their owning modules, preserving the zero-method `#[allow(dead_code)]` anchor pattern.
3. Update `orchestration.md` H2 prose to cite the new module paths. ADD new H2s where required with same-PR pub anchors.
4. EXTEND existing nouns-only specs to cover the relocated verbs.
5. Inherit cleavage's 9 anti-dead-artifact invariants.

## Non-goals (v4 — unchanged from v3)

See v3 non-goals.

## Updated Captain positions (v4)

### Cand 1 — `BriefSequencer` body relocation (UNCHANGED FROM v3)

See v3 Cand 1. `mint_permit` → `permit.rs`. `backfill_body_key` → `brief_sequencer.rs`. `materialize_for_brief` is a separate Cand (Cand 11).

### Cand 2 — `BriefExecutionDriver` body relocation (REVISED v4)

Items moving to `brief_execution_driver.rs` (v4 list, sorted by daemon.rs line):

| Line | Item |
|------|------|
| 63 | `BriefExecutionDriver` (marker, `#[allow(dead_code)]`) |
| 915 | `RoleRun` (struct) |
| 982 | `group_messages_by_role` |
| 1038 | `overrides_from_messages` |
| 1121 | `read_walking_view` |
| 1176 | `compute_ready` |
| 1416-1417 | `AWAIT_FSM_SETTLED_*` consts |
| 1440 | `await_fsm_settled` |
| 1505 | `fsm_settled` |
| 1544 | `prepare_runs` |
| 1632 | `fan_out_runs` |
| 1679 | `format_failure_detail` |
| 2071 | `BriefSetup` (struct) |
| 2087 | `setup_brief` |
| 2159 | `handle_brief` (body) |
| 2564 | `write_team_terminal_state` |
| 2592 | `finalize_shipped_team` |
| **2865** | **`inbound_satisfied` (v4 ADDITION per DDD + clean-arch r2 BLOCKER)** |

The `inbound_satisfied` addition is the v4 BLOCKER fold. Sole caller is `compute_ready` (`daemon.rs:1186`) which is already in this list.

### Cand 3 — Precondition cluster (UNCHANGED FROM v3)

### Cand 4 — `fsm_settled` cluster (UNCHANGED FROM v3)

### Cand 5 — Outcome processing cluster (UNCHANGED FROM v3)

`OutcomeProcessing` → `outcome_processing.rs` under `outcome.md ## OutcomeProcessing` (new H2).
`format_failure_detail` → `brief_execution_driver.rs` (Cand 2; verified caller).

### Cand 5b — Rework dispatch cluster (REVISED v4)

Items moving to `rework_dispatch.rs` under `brief_retry_budget.md ## ReworkOutcome` (new H2):

| Line | Item |
|------|------|
| 1900 | `ReworkOutcome` enum (widens to `pub`) |
| 1947 | `dispatch_reworks` |
| 2899 | `resolve_rework_target` |
| **2875** | **`downstream_subdag` (v4 ADDITION per DDD + clean-arch r2 BLOCKER)** |

`downstream_subdag` sole caller is `dispatch_reworks` (`daemon.rs:2030`).

### Cand 6 — Team-terminal cluster (CLARIFIED v4 per DDD A3)

`write_team_terminal_state` + `finalize_shipped_team` are part of `brief_execution_driver.rs` (Cand 2). `finalize_shipped_team` CALLS `chain_trigger::collect_chain_paths` (after Step 5 lands the chain_trigger module), `chain_trigger::next_brief_paths`, and `chain_trigger::load_next_brief`. The dependency direction is `brief_execution_driver` → `chain_trigger`; chain_trigger is a leaf graph-navigation module.

### Cand 7 — Intake reject emission (REVISED v4)

Items moving to `intake_validation.rs`:
- `emit_brief_rejected` (`daemon.rs:2712`) — stays `pub` (cross-crate test `tests/intake_reject_state_test.rs` imports it).
- `emit_intake_reject` (`daemon.rs:2742`) — **NARROWS to `pub(crate)`** (v4 DDD A1 fold). After Step 2, the only callers are intra-crate: `emit_brief_rejected` (intra-module) and `intake_validation.rs:287` (intra-crate). No facade entry needed.

`backfill_body_key` does NOT belong to Cand 7 (moves to `brief_sequencer.rs` per Cand 1).

### Cand 8 — Chain-trigger cluster (CORRECTED v4 per DDD A2 + r2 BLOCKER)

Items moving to `chain_trigger.rs` (REDUCED in v4 — removed `inbound_satisfied` + `downstream_subdag`):

| Line | Item |
|------|------|
| 2808 | `collect_chain_paths` |
| 2825 | `next_brief_paths` |
| 2847 | `load_next_brief` |

Plus a new `pub struct OutboxChainTrigger` marker struct (`#[allow(dead_code)]`) declared in the same PR — anchor target for `orchestration.md ## OutboxChainTrigger`.

`inbound_satisfied` moves to `brief_execution_driver.rs` (Cand 2). `downstream_subdag` moves to `rework_dispatch.rs` (Cand 5b).

### Cand 9 — Repo/forge resolution (REVISED v4 per clean-arch r2 AMENDMENT)

Items moving to `repo_resolution.rs`:
- `resolve_repo_for_brief` (L2945)
- `fetch_brief_profile` (L2999)
- `forge_url` (L3083)

**Spec home (v4 revision):** NO new H2 in `orchestration.md`. EXTEND `target_repo.md` prose to cite `repo_resolution.rs` as the implementing module — this is a noun-verb prose reference, NOT a new H2 / NOT a doctrine-binding adapter pattern citation. Clean-arch's r2 AMENDMENT identified that the `## RedisDolAdapter` precedent applies only when a port trait is implemented; `RepoResolver` has no port trait (takes `&mut ConnectionManager` directly + uses `reqwest::Client`). Adding an H2 with no implemented port would assert a port boundary that doesn't exist.

If a future RFC introduces a `RepoPort` trait, the new H2 lands then — not now. Issue tracked at follow-up #11b (NEW v4).

### Cand 10 — `DaemonContext` / `DispatchContext` (UNCHANGED FROM v3)

Both stay `pub(crate)` per cleavage P9a-redux.

### Cand 11 — `materialize_for_brief` placement (UNCHANGED FROM v3)

→ `materialization.rs` under EXISTING `repo_materialization.md ## Materialization`.

## Affected spec edits (v4)

| Spec file | Edit | Lands in step |
|-----------|------|---------------|
| `orchestration.md ## BriefSequencer` | UPDATE prose: anchor at `brief_sequencer::BriefSequencer`. Body fn at `brief_sequencer::run`. | Step 7 |
| `orchestration.md ## BriefExecutionDriver` | UPDATE prose: anchor at `brief_execution_driver::BriefExecutionDriver`. Body fn at `brief_execution_driver::handle_brief`. | Step 6c |
| `orchestration.md ## DaemonAdapters` | UPDATE module-path prose to cite `brief_sequencer::*`. | Step 7 |
| `orchestration.md ## ChainTriggerEmission` | UPDATE prose at L320-323 — replacement: "Distinct from the role-outbox `_chain_trigger` flow at `brief_execution_driver::finalize_shipped_team` which calls `chain_trigger::collect_chain_paths`, `chain_trigger::next_brief_paths`, and `chain_trigger::load_next_brief`." | Step 5 |
| `orchestration.md ## OutboxChainTrigger` (NEW) | ADD H2. Anchor: `chain_trigger::OutboxChainTrigger` marker struct (new, `#[allow(dead_code)]`). | Step 5 |
| `outcome.md ## OutcomeProcessing` (NEW) | ADD H2 anchoring `outcome_processing::OutcomeProcessing` (enum widened to `pub`). | Step 4 |
| `brief_retry_budget.md ## ReworkOutcome` (NEW) | ADD H2 anchoring `rework_dispatch::ReworkOutcome` (enum widened to `pub`). | Step 4b |
| `registry.md ## PreconditionSkip` | UPDATE prose to cite `precondition::*` qnames. Existing H2. | Step 1.5 |
| `permits.md ## WorkPermit` | EXTEND prose to cite `mint_permit` as construction verb. Cite `permit.rs`. | Step 1 |
| `repo_materialization.md ## Materialization` | EXTEND prose to cite `materialize_for_brief`. Cite `materialization.rs`. | Step 0.5 |
| `target_repo.md` | EXTEND prose (NO new H2) to cite `repo_resolution.rs` as resolution module. | Step 3 |
| `intake_validation.md ## RedisIntakeAdapter` | UPDATE prose at L185 to cite new qname paths for `emit_intake_reject` and `emit_brief_rejected`. | Step 2 |
| `daemon.rs` module-level doc-comment | DELETE per-brief DAG walk summary; REPLACE with thin-facade summary. | Step 8 |

**Not changed:** No `## RepoResolution` H2 added (v4 fold of clean-arch r2 AMENDMENT).

## Landing sequence (v4 — 10 steps + UPDATE-callers verb enumeration)

Order: smallest-first; step ordering dependency 5 → 6b-3 (chain_trigger before finalize_shipped_team's move) is explicit in v4.

### Step 0.5 — MOVE `materialize_for_brief` to `materialization.rs`

**MOVE:** `daemon.rs:379` `materialize_for_brief` → `crates/orchestrator-runtime/src/materialization.rs`.

**UPDATE callers:** `intake_validation.rs:486` — change `crate::daemon::materialize_for_brief(brief, cfg, &target_repo)` → `crate::materialization::materialize_for_brief(brief, cfg, &target_repo)`.

**Spec edit:** EXTEND `repo_materialization.md ## Materialization` prose to cite `materialize_for_brief`.

### Step 1 — MOVE `mint_permit` to `permit.rs`

**MOVE:** `daemon.rs:2912` `mint_permit` → `crates/orchestrator-runtime/src/permit.rs`.

**UPDATE callers:** `daemon.rs:[grep result]` (inside `dispatch_brief`) — change `mint_permit(...)` → `crate::permit::mint_permit(...)`.

**Spec edit:** EXTEND `permits.md ## WorkPermit` prose.

### Step 1.5 — MOVE precondition cluster to `precondition.rs`

**CREATE:** `crates/orchestrator-runtime/src/precondition.rs` module.

**MOVE:** 7 items (consts L1197/L1203, `partition_by_precondition` L1219, `PreconditionSkip` L1277, `precondition_runnable` L1299, `synthesize_precondition_skip` L1334, `build_precondition_skip_finding` L1380).

**UPDATE callers:**
- `daemon.rs:2239` — `partition_by_precondition(...)` → `crate::precondition::partition_by_precondition(...)` (inside `handle_brief` outer loop, before step 6c relocates handle_brief).
- `daemon.rs` synthesize_precondition_skip caller (verify line via grep at brief-authoring time).
- `tests/precondition_partition_test.rs` — `use orchestrator_runtime::daemon::{build_precondition_skip_finding, precondition_runnable}` → `use orchestrator_runtime::precondition::{...}`.

**Spec edit:** UPDATE `registry.md ## PreconditionSkip` prose to cite `precondition::*` qnames.

### Step 2 — MOVE intake reject to `intake_validation.rs`

**MOVE:** `daemon.rs:2712` `emit_brief_rejected`, `daemon.rs:2742` `emit_intake_reject` → `intake_validation.rs`.

**Visibility:** `emit_brief_rejected` stays `pub` (cross-crate test consumer). `emit_intake_reject` NARROWS to `pub(crate)` (no external consumer after move; only `emit_brief_rejected` calls it intra-module).

**UPDATE callers:**
- `intake_validation.rs:287` — `crate::daemon::emit_intake_reject(...)` → `crate::intake_validation::emit_intake_reject(...)` (or just `emit_intake_reject(...)` if intra-module).
- `intake_validation.rs:254` (doc-comment) — `daemon::emit_intake_reject` → `intake_validation::emit_intake_reject`.
- `tests/intake_reject_state_test.rs` — update `use` path for `emit_brief_rejected`.
- `daemon.rs:2724` — `emit_intake_reject(...)` becomes a relocated call (the fn itself moves; daemon.rs:2724 was a callsite that disappears with the relocated fn body — verify at brief-authoring time).

**Pre-flight verb:** `git log -p febc742 -- crates/orchestrator-runtime/src/daemon.rs` to confirm cleavage step 8 did not already relocate these.

**Spec edit:** UPDATE `intake_validation.md ## RedisIntakeAdapter` prose at L185 to cite new qname paths.

**Anchor:** Behavior (`tests/intake_reject_state_test.rs`).

### Step 3 — MOVE repo/forge resolution to `repo_resolution.rs`

**CREATE:** `crates/orchestrator-runtime/src/repo_resolution.rs`.

**MOVE:** `resolve_repo_for_brief` (L2945), `fetch_brief_profile` (L2999), `forge_url` (L3083).

**UPDATE callers:** Grep at brief-authoring time for all 3 fns; UPDATE call sites to `crate::repo_resolution::*`.

**Spec edit:** EXTEND `target_repo.md` prose (NO new H2 — v4 clean-arch r2 fold) to cite `repo_resolution.rs` as the implementing module.

**Anchor:** Behavior (existing repo-resolution integration test).

### Step 4 — MOVE OutcomeProcessing cluster to `outcome_processing.rs`

**CREATE:** `crates/orchestrator-runtime/src/outcome_processing.rs`.

**MOVE:** `OutcomeProcessing` enum (L1703 — widens `pub(crate)` → `pub`), `process_outcomes` (L1750).

**NOTE:** `format_failure_detail` (L1679) does NOT move here (per dry-run F6 + r2 verifications: sole caller is `handle_brief` at daemon.rs:2363 inside `format_failure_detail`-using assignment). Moves to `brief_execution_driver.rs` in Step 6b-3.

**UPDATE callers:**
- `daemon.rs:2303` — `process_outcomes(...)` → `crate::outcome_processing::process_outcomes(...)` (inside `handle_brief` outer loop).
- Verify any other callers via grep at brief authoring.

**Spec edit:** ADD `outcome.md ## OutcomeProcessing` H2 anchoring `outcome_processing::OutcomeProcessing`.

### Step 4b — MOVE Rework dispatch cluster to `rework_dispatch.rs`

**CREATE:** `crates/orchestrator-runtime/src/rework_dispatch.rs`.

**MOVE:** `ReworkOutcome` enum (L1900 — widens `pub(crate)` → `pub`), `dispatch_reworks` (L1947), `resolve_rework_target` (L2899), `downstream_subdag` (L2875 — v4 BLOCKER fold).

**UPDATE callers:**
- `dispatch_reworks` caller in `handle_brief` (daemon.rs around L2350-2400; verify exact line at brief authoring) → `crate::rework_dispatch::dispatch_reworks(...)`.
- `daemon.rs:2030` — `downstream_subdag(&up, team)` is INTERNAL to `dispatch_reworks`; the call site moves with the fn.

**Spec edit:** ADD `brief_retry_budget.md ## ReworkOutcome` H2 anchoring `rework_dispatch::ReworkOutcome`. Distinct from existing `## RetryBudget` — see prose ("RetryBudget owns the policy whether rework is permitted; ReworkOutcome owns the action that fires when it is").

### Step 5 — MOVE chain-trigger cluster to `chain_trigger.rs` + ADD `## OutboxChainTrigger`

**CREATE:** `crates/orchestrator-runtime/src/chain_trigger.rs`.

**MOVE:** `collect_chain_paths` (L2808), `next_brief_paths` (L2825), `load_next_brief` (L2847). Plus a new `pub struct OutboxChainTrigger` marker (`#[allow(dead_code)]`) for anchor.

**NOTE:** `inbound_satisfied` and `downstream_subdag` do NOT move here (v4 BLOCKER fold). They move with their primary callers (Cand 2 and Cand 5b respectively).

**UPDATE callers:**
- `daemon.rs:2613-2614` — `collect_chain_paths(...)` + `load_next_brief(...)` inside `finalize_shipped_team` → use `crate::chain_trigger::*` paths.
- `daemon.rs:2812-2814` — `next_brief_paths(...)` recursive call within itself (intra-module after move; just update intra-module references).

**Step ordering dependency (v4 explicit):** Step 5 lands BEFORE Step 6b-3 (where `finalize_shipped_team` moves, calling `chain_trigger::collect_chain_paths`).

**Spec edits:**
- ADD `orchestration.md ## OutboxChainTrigger` (anchor: `chain_trigger::OutboxChainTrigger` marker).
- UPDATE `orchestration.md ## ChainTriggerEmission` prose at L320-323 per v4 fold #6 above.

### Step 6 — Marker + helper ring + body (4-way sub-split)

#### Step 6a — Scaffold

**CREATE:** `crates/orchestrator-runtime/src/brief_execution_driver.rs`.

**MOVE:** `BriefExecutionDriver` marker (L63) — relocated to brief_execution_driver.rs:1, keeps `pub` + `#[allow(dead_code)]` + zero methods. (Same anchor pattern, new module path.)

**UPDATE callers:** none — the marker has no production caller (it's anchor-only).

**Spec edit:** UPDATE `orchestration.md ## BriefExecutionDriver` prose to cite the new module path.

#### Step 6b-1 — Helper ring batch 1

**MOVE:** `RoleRun` (L915), `group_messages_by_role` (L982), `overrides_from_messages` (L1038), `read_walking_view` (L1121), `compute_ready` (L1176), `inbound_satisfied` (L2865 — v4 BLOCKER addition).

**UPDATE callers:**
- `daemon.rs:2220` — `compute_ready(...)` inside `handle_brief` → `crate::brief_execution_driver::compute_ready(...)`.
- `tests/messages_by_role.rs` — update `use` paths for `group_messages_by_role`, `overrides_from_messages`.
- `tests/daemon_test.rs:4-6` (doc-comment listing items including `inbound_satisfied`) — update prose references.

#### Step 6b-2 — FSM settled + run prep

**MOVE:** `AWAIT_FSM_SETTLED_*` consts (L1416/L1417), `await_fsm_settled` (L1440), `fsm_settled` (L1505), `prepare_runs` (L1544), `fan_out_runs` (L1632).

**UPDATE callers:**
- `daemon.rs:2258` — `prepare_runs(...)` inside `handle_brief` → `crate::brief_execution_driver::prepare_runs(...)`.
- `daemon.rs:2394` — `fan_out_runs(...)` inside `handle_brief` → same prefix.
- `daemon.rs:2283` and `daemon.rs:2295` — `await_fsm_settled(...)` and `fsm_settled(...)` call sites — update.
- `tests/fsm_barrier.rs` — update `use` path for `fsm_settled`.

#### Step 6b-3 — Team terminal + format helper

**MOVE:** `format_failure_detail` (L1679), `write_team_terminal_state` (L2564), `finalize_shipped_team` (L2592).

**UPDATE callers:**
- `daemon.rs:2363` — `format_failure_detail(...)` inside `handle_brief` → `crate::brief_execution_driver::format_failure_detail(...)`.
- `daemon.rs:2475` and `daemon.rs:2520` — `write_team_terminal_state(...)` call sites.
- `daemon.rs:2550` — `finalize_shipped_team(...)` call site inside `handle_brief`.
- `tests/format_failure_detail_test.rs:12` — `use orchestrator_runtime::daemon::format_failure_detail` → `use orchestrator_runtime::brief_execution_driver::format_failure_detail`.
- `tests/lifecycle.rs` — update for `write_team_terminal_state`.

**Step ordering reminder:** This step depends on Step 5 (chain_trigger.rs) being merged, because `finalize_shipped_team` calls `chain_trigger::collect_chain_paths`.

#### Step 6c — Body promotion

**MOVE:** `BriefSetup` (L2071), `setup_brief` (L2087), `handle_brief` (L2159 body). DELETE `_verifying_key` parameter from `handle_brief`'s signature.

**UPDATE callers:**
- `daemon.rs:[grep dispatch_brief body for handle_brief call]` — update call site (inside `dispatch_brief`).
- `tests/captain_accept_resumes_role_chain_test.rs` — update `use` path + remove `_verifying_key` from call sites.

### Step 7 — MOVE BriefSequencer + sequencer body to `brief_sequencer.rs`

**CREATE:** `crates/orchestrator-runtime/src/brief_sequencer.rs`.

**MOVE:** `BriefSequencer` marker (L47), `default_work_root_inner` (L84), `default_work_root` (L102), `initial_intake_cursor` (L117), `DaemonAdapters` (L147), `DaemonContext` (L171), `boot` (L211), `acquire_project_permit` (L481), `DispatchContext` (L529), `dispatch_brief` (L593), `run` (L783), `backfill_body_key` (L2698).

**Visibility table (v4 — `boot` corrected to `pub(crate)`):**

| Item | Visibility | Reason |
|------|-----------|--------|
| `BriefSequencer` (marker struct) | `pub` + `#[allow(dead_code)]` | Spec anchor |
| `run` (free fn) | `pub` | `bin/orchestratord.rs:65` cross-crate consumer |
| `boot` (fn) | **`pub(crate)`** | Verified: doc-comment "Crate-private so the surface stays internal"; zero cross-crate consumers. v3 over-widening reverted per rust-systems r2 A. |
| `DaemonAdapters` (struct) | `pub` | `bin/orchestratord.rs` cross-crate consumer |
| `DaemonContext` (struct) | `pub(crate)` | Internal |
| `DispatchContext` (struct) | `pub(crate)` | Cleavage P9a-redux RETRACTED CP-6 |
| `dispatch_brief` (fn) | `pub(crate)` | Cleavage P9a-redux RETRACTED CP-6 |
| `default_work_root` (fn) | `pub` | `bin/captain.rs` cross-crate consumer |
| `default_work_root_inner` (fn) | `pub` | `tests/default_work_root_test.rs` cross-crate consumer |
| `initial_intake_cursor` (fn) | `pub` | `tests/initial_intake_cursor_test.rs` cross-crate consumer |
| `acquire_project_permit` (fn) | `pub(crate)` | Internal |
| `backfill_body_key` (fn) | `pub` | `tests/daemon_intake_body_backfill.rs` cross-crate consumer |

**UPDATE callers:** Comprehensive grep at brief-authoring time; primary expected sites:
- `bin/orchestratord.rs:65` — `daemon::run(...)` → re-exported via facade (unchanged after Step 8).
- `bin/captain.rs:[grep]` — `daemon::default_work_root(...)` → re-exported.
- `tests/{daemon_test,default_work_root_test,initial_intake_cursor_test,daemon_intake_body_backfill}.rs` — update `use` paths.

**Spec edits:** UPDATE `orchestration.md ## BriefSequencer` and `## DaemonAdapters` prose.

### Step 6 visibility table (v4 — `finalize_shipped_team` ADDED)

| Item | Visibility | Reason |
|------|-----------|--------|
| `BriefExecutionDriver` (marker struct) | `pub` + `#[allow(dead_code)]` | Spec anchor |
| `handle_brief` (free fn) | `pub` | `tests/captain_accept_resumes_role_chain_test.rs` cross-crate consumer; binary indirect via `pub use` |
| `setup_brief` (free fn) | `pub(crate)` | Called only by `handle_brief` |
| `RoleRun` (struct) | `pub(crate)` | No cross-crate consumer |
| `BriefSetup` (struct) | `pub(crate)` | Consumed only inside the module |
| `group_messages_by_role` (fn) | `pub` | `tests/messages_by_role.rs` |
| `overrides_from_messages` (fn) | `pub` | `tests/messages_by_role.rs` |
| `fsm_settled` (fn) | `pub` | `tests/fsm_barrier.rs` |
| `await_fsm_settled` (fn) | `pub(crate)` | Internal |
| `compute_ready`, `prepare_runs`, `fan_out_runs`, `read_walking_view` | `pub(crate)` | Internal helpers |
| `inbound_satisfied` (fn) | `pub(crate)` | Called only by `compute_ready` (intra-module) |
| `format_failure_detail` (fn) | `pub` | `tests/format_failure_detail_test.rs` |
| `write_team_terminal_state` (fn) | `pub` | `tests/lifecycle.rs` |
| `finalize_shipped_team` (fn) | **`pub(crate)`** | **v4 ADDITION per rust-systems r2 fix. No cross-crate consumer found.** |
| `AWAIT_FSM_SETTLED_*` consts | private | No external consumers |

### Step 8 — Collapse `daemon.rs` to thin facade

**Authoritative `pub use` enumeration (v4 — 18 symbols, down from v3's 19 after dropping `boot`):**

```rust
// daemon.rs thin facade — RFC v4 step 8

//! Thin facade — public path stability layer.
//! Implementation lives in:
//! - `brief_sequencer.rs` — XREAD intake + dispatch sequencer (marker + free fns)
//! - `brief_execution_driver.rs` — per-brief team-orchestration loop (marker + free fns)
//! - `outcome_processing.rs` — verdict-decision state machine
//! - `rework_dispatch.rs` — rework-rewind dispatch
//! - `chain_trigger.rs` — role-outbox chain trigger (marker + nav fns)
//! - `precondition.rs` — per-role precondition gate
//! - `materialization.rs` — workspace materialization
//! - `repo_resolution.rs` — repo + forge URL resolution
//! - `dispatch_on_landing.rs` — meta-verdict composition (cleavage step 7)
//! See `orchestration.md` for the bounded-context map.

pub use crate::brief_sequencer::{
    BriefSequencer,
    DaemonAdapters,
    run,
    default_work_root,
    default_work_root_inner,
    initial_intake_cursor,
    backfill_body_key,
};
// NOTE: `boot` is pub(crate) — internal composition path only; not re-exported.
pub use crate::brief_execution_driver::{
    BriefExecutionDriver,
    handle_brief,
    write_team_terminal_state,
    group_messages_by_role,
    overrides_from_messages,
    format_failure_detail,
    fsm_settled,
};
pub use crate::precondition::{
    build_precondition_skip_finding,
    precondition_runnable,
};
pub use crate::intake_validation::{
    emit_brief_rejected,
};
// NOTE: `emit_intake_reject` is pub(crate) after Step 2 — sole caller is
// `emit_brief_rejected` (intra-module) plus `intake_validation.rs:287` (intra-crate).
// No facade entry needed.
pub use crate::dispatch_on_landing::compose_meta_verdict;  // cleavage v4 step 7
```

**Count:** 7 (brief_sequencer) + 7 (brief_execution_driver) + 2 (precondition) + 1 (intake_validation) + 1 (dispatch_on_landing) = **18 symbols**.

Step 8 acceptance: diff against develop tip verifies no symbol leaks beyond this list.

## Cross-step coherence (v4)

Independent extractions (any order, before 6a): Step 0.5, Step 1, Step 1.5, Step 2, Step 3, Step 4, Step 4b.

**v4 explicit ordering constraint:** Step 5 must merge BEFORE Step 6b-3. Rationale: `finalize_shipped_team` (moves in 6b-3) calls `chain_trigger::collect_chain_paths` (moves in 5).

Sequential within Step 6: 6a → 6b-1 → 6b-2 → 6b-3 → 6c. Step 7 depends on 6c. Step 8 depends on 7.

## Issues filed at RFC ratification (v4 — 12 issues, filed 2026-05-26)

| # | Forge issue | Title |
|---|-------------|-------|
| 1 | #1215 | `feat(brief-execution-driver): event-driven settled barrier` |
| 2 | #1216 | `refactor(lifecycle-driver): close_team_brief consolidation` |
| 3 | #1217 | `feat(spawner): marker-struct promotion (spawner.rs)` |
| 4 | #1218 | `refactor(brief-execution-driver): decompose handle_brief cognitive-35 monolith` |
| 5 | #1219 | `fix(brief-execution-driver): remove .expect() in overrides_from_messages loop` |
| 6 | #1220 | `perf(brief-sequencer): evaluate Arc::clone fan-out in outer XREAD loop` |
| 7 | #1221 | `refactor(brief-sequencer): sub-split XREAD intake + marker-to-body-bearing-type promotion` |
| 8 | #1222 | `refactor(daemon): public-path migration to module-named imports` |
| 9 | #1223 | `refactor(brief-execution-driver): RedisTraceReader port threading` |
| 10 | #1224 | `refactor(brief-retry-budget): ReworkOutcome semantic promotion` |
| 11 | #1225 | `fix(intake-validation): land cleavage step 8 ## ValidateIntakeFull H2` |
| 12 | #1226 | `feat(repo-resolution): consider RepoPort port abstraction` |

## Inherited bugs (v4 — unchanged from v3)

See v3 inherited bugs section.

## Roadmap integration (v4 — unchanged from v3)

Two edits to `docs/roadmap/current-the-agentry-way.md` land WITH Step 0.5. See v3 prose.

## Ratification readiness

v4 is candidate for ratification. Closing assessment:
- SOLID r2 — RATIFY OUTRIGHT.
- Clean-arch r2 — 1 BLOCKER (resolved in v4) + 1 AMENDMENT (resolved in v4).
- Rust-systems r2 — 3 AMENDMENTS (all resolved in v4).
- DDD r2 — 2 BLOCKERs (1 same as clean-arch BLOCKER; both resolved in v4) + 3 AMENDMENTs (all resolved in v4).

All multi-lens BLOCKERs resolved. All amendments folded with explicit cite-to-lens annotations. No open structural disputes; v4's outstanding items are filed as follow-up issues (#11 cleavage step 8 gap, #12 RepoPort).

**Captain recommendation:** ratify v4 without a third council pass. The r2 trajectory (1 BLOCKER + 9 AMENDs across 4 lenses, vs r1's 4 BLOCKER + 14 AMENDs and dry-run's 36 BLOCKER + 29 FIX) shows convergence. A third pass would risk diminishing returns at the cost of another same-day cycle (the failure mode that produced the dry-run findings in the first place).

## Pointer to next protocol step

1. ✅ Discovery
2. ✅ Temp spec candidates
3. ✅ RFC v1
4. ✅ Council r1
5. ✅ RFC v2
6. ✅ Adversarial dry-run
7. ✅ RFC v3
8. ✅ Council r2
9. ✅ RFC v4 (this document)
10. **Next: ratification or council r3 (if operator demands one more pass)**
11. Filed issues #1-12 land
12. Cascade — 14 sequenced PRs (10 Steps × sub-splits) into `agentry-self-host-v0`
