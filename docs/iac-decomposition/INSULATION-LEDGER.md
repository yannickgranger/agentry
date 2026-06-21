# IaC insulation ledger

Tracks the **one-hexagon-at-a-time** insulation of the IaC layer. The board is
the "where are we"; the log is append-only. Nothing is carved yet (Pass-1
skeleton).

## Binding invariants — every insulation step

These are the user's hard requirement ("never leave dead code, orphan
abstractions; a highly testable system") made mechanical. Each is checkable, not
aspirational.

1. **Reap first.** Dead code in a hexagon's territory is removed *before* the
   carve, so the manifest never catalogs a corpse as a member. Checked by cfdb
   (a `pub` item with no callers) + the dead-code reaping pass (Phase 0 below).
2. **Move, not copy** (Regime A — `docs/safe-splitting-methodology.md`). A carve
   is behaviour-neutral relocation: zero new abstractions, zero recreation.
   Checked by cfdb diff (the qname moved, not duplicated) + graph-specs
   (`0 violations` before and after).
3. **No orphan abstraction.** Every `pub` port has ≥1 adapter **and** ≥1 caller;
   every `pub` type has exactly one `##` spec heading; every `##` heading backs a
   `pub` type. Checked by the per-hexagon cfdb fence + graph-specs
   concept-equivalence.
4. **Bisect-testable** (the acceptance criterion for `insulated`). The port is
   load-bearing enough to test each side in isolation: fake the port to test the
   domain; contract-test the fake **and** the real adapter (§6 Double
   Faithfulness). Tests live in a peer `tests/` crate (`arch-ban-inline-cfg-test`).
5. **Fence lands with the carve.** The dependency-direction cfdb rule for the
   hexagon ships in the same PR as its carve — one rule per PR, zero existing
   violations, no baseline/ratchet (CLAUDE.md §6.8).

A step that cannot satisfy all five is **not** an insulation step — it is a
re-architecture (Regime B) and goes through its own RFC + council first.

## Insulation board

Order is **easiest-first** (least-coupled → most), provisional — the Pass-3
council may reorder. Per-hexagon steps: `reap → carve → test → fence`.

| order | # Hexagon | reap | carve | test | fence | state |
|---|---|---|---|---|---|---|
| 1 | 6 Execution *(port already in kernel → finalize, don't carve)* | ☐ | ☐ | ☐ | ☐ | candidate |
| 2 | 2 Secrets | ☐ | ☐ | ☐ | ☐ | candidate |
| 3 | 1 Render *(pure-fn lift)* | ☐ | ☐ | ☐ | ☐ | candidate |
| 4 | 3 Image | ☐ | ☐ | ☐ | ☐ | candidate |
| 5 | 5 Substrate-Verify | ☐ | ☐ | ☐ | ☐ | candidate ⚠ CB-1 |
| 6 | 4 Substrate-Provision | ☐ | ☐ | ☐ | ☐ | candidate ⚠ CB-1 |
| 7 | 7 Agent-Spawn *(after uniform-member dissolve)* | ☐ | ☐ | ☐ | ☐ | candidate ⚠ CB-2 |
| 8 | 8 Topology-Reconciler *(build new)* | ☐ | ☐ | ☐ | ☐ | candidate ⚠ CB-3 |

Order rationale: Execution is `veneer-near` (port/adapter already split) so it
finalizes cheaply and proves the test+fence pattern; Secrets has its own adapter
crate already; Render is a pure-fn lift. The Substrate pair waits on CB-1; Spawn
waits on the uniform-member dissolve (CB-2); Topology-Reconciler is net-new.

> Carving is **Captain-direct** — the fleet spawns *through* the substrate being
> migrated, so dispatching IaC self-work is circular (`feedback_no_fleet_during_iac`).
> No `just redeploy` to validate (`feedback_no_just_redeploy_fleet_infra`).

## Coordination — the dead-code reaping pass (Phase 0)

A parallel agent is removing dead code from the IaC crates. That reap **is**
Phase 0 of every insulation. The manifest must be built/finalized on the
**reaped** tree:

- Do **not** populate a hexagon's member list as `ratified` until its territory
  is reaped (else a reaped symbol leaves an orphan entry).
- A hexagon's `reap ☑` is set only when cfdb shows zero no-caller `pub` items in
  its territory.

## Log *(append-only — newest first)*

_Empty. The first entry lands when Pass-4 transcription begins._

<!--
Entry template:
### <date> — <hexagon> — <step: reap|carve|test|fence>
- PR: #<n>
- cfdb proof: <query → result>
- graph-specs: <0 violations before/after>
- moved (not copied): <qnames>
- tests added: <peer tests/ crate + contract test>
-->
