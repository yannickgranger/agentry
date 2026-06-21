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

## Council-surfaced carve findings (pass 1 — 2026-06-21)

The ratifying council (`RFC-unifying-iac.md ## 13`) surfaced concrete,
behaviour-neutral carves. Sequenced cheapest-first; each is a Regime-A move under
the binding invariants above. The easiest-first board is re-cut to the RFC's six
hexagons during Pass-4 transcription; **C1 is the recommended first carve** — it
severs the load-bearing boundary and proves the bisect.

### C1 — sever `orchestrator-runtime → execution-podman` (BF-1), highest value

The application layer reaches into the adapter at **five** library sites (three
fix categories). The Cargo dep must survive **only in the composition-root
binaries**.

| Site | Symbol | Category | Fix |
|---|---|---|---|
| `reaper_ports.rs:24`, `daemon_resume.rs:17` | `container_name` | pure derivation | `RunHandle::for_agent(brief_id, agent_id)` in `orchestrator-types` derives it internally; both imports vanish |
| `cli_abort.rs:24` | `teardown_container`, `ContainerTeardownUrgency` | adapter lifecycle op | new `Executor::teardown(agent_id, urgency)` port method + `TeardownUrgency` enum in the kernel |
| `watchdog.rs:21-22` | `kill_container_argv`, `kill_stderr_is_already_gone`, `teardown_container` | adapter op + podman literals | same port method; the podman-literal helpers become adapter-internal |
| `brief_execution_driver.rs:1262` | `check_container_sha_freshness` | infra-coupled (reads Redis) | move **inside** the `Executor::dispatch` adapter impl — NOT a port method (a Redis read crossing the port boundary would leak infra); keep `pub` only for the peer test in `execution-podman/tests/` |

Fence: an `arch-ban-execution-podman-import-outside-bin` cfdb rule lands with the
carve (one rule, zero existing violations after the fixes). Compile-cost win:
spawner changes then recompile only the composition root, not the whole app layer.

### C2 — realize the orchestrator seam as narrow traits by concern (BF-2)

`Executor` (per-brief; exists, kernel) + `Provisioner` (member converge; exists)
+ `FleetObserver`/`LivenessSource` (fleet observe; new — C4). One podman adapter
implements all three; a Nomad adapter implements each independently. Follow-on
(lower priority): an observe-only `ContainerLivenessProbe` sub-trait for the
observe-only callers (reaper, `daemon_resume`).

### C3 — generic `Member` + `MemberCharacteristics` enum (BF-5)

Dissolve `SubstrateSpec`'s flat fields into `Vec<Member>`; `Member { lifecycle,
characteristics: MemberCharacteristics }`, the enum
(`Redis(RedisInstance) | Meili(MeiliManifest) | Network(NetworkSpec) |
Batch(BatchSpec) | …`) in `provisioning-model` — concrete named arms, **no
generics / associated types**. Topology matches on variant **identity** only
(reconcile-ordering + the `store_role` cross-member invariant: "no two members
share a `store_role`"); inner structs are destructured only inside `Provisioner`
adapter methods. Match-exhaustion surface today: 4 sites (localpodman.rs:177,
spawner.rs:399, provisioning-model lib.rs:776, render.rs:110).

### C4 — `FleetObserver`/`LivenessSource` port + `ActualTopology` types (BF-4)

New driven port for fleet-wide observe (per-role headcount + spec version),
distinct from per-brief `Executor.observe`. Port + return types
(`ActualTopology`/`MemberStatus`) pre-land in a **`topology-ports` crate**
(Topology's port family) depending on `orchestrator-types`; the fleet-observe
adapter depends on `topology-ports`. Acyclic.

### C5 — extract brief-lifecycle from the execution layer (BF-1 SRP corollary)

`event_loop.rs`'s `timed_out` budget check + `compute_verdict` are
brief-lifecycle concerns; extract to the brief-lifecycle layer that consumes the
trace stream. The execution layer's job stays: run-container / pipe-events /
attribute-exit.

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
