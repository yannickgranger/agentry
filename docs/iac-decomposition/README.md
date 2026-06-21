# IaC decomposition — the hexagon knowledge graph

The IaC layer (`provisioning*`, `execution-podman`, the to-be topology
reconciler) was built as a **horizontal "burger"** — layers, not concepts. This
directory is the **durable knowledge graph** for re-mapping it into **vertical,
isolation-testable hexagons**, one at a time, without ever leaving dead code or
orphan abstractions.

This is the single priority before the fleet can be revived
(`CLAUDE.md ## IaC decomposition`).

## Start here

→ **[METHODOLOGY.md](./METHODOLOGY.md)** — what we are doing, why it gates the
fleet, and how (the recursive multi-pass + the per-hexagon insulation loop).

## Files

| File | Role |
|---|---|
| [METHODOLOGY.md](./METHODOLOGY.md) | The narrative + the method. Read first. |
| [HEXAGON-MAP.md](./HEXAGON-MAP.md) | The candidate node table (ports, adapters, pure domain, insulation-state), the contested-boundary register (CB-1..CB-4), the vertical-slice incidence matrix. |
| [BEHAVIOUR-INVENTORY.md](./BEHAVIOUR-INVENTORY.md) | The §11 coverage checklist — *what* the legacy + intents do, mapped onto the hexagons; proves no behaviour is orphaned by the clean design. The council's BF-1..BF-5 agenda. |
| [PASS2-USECASE-CATALOG.md](./PASS2-USECASE-CATALOG.md) | Loop pass 2 — every roadmap use-case (all 7 files) stress-tested against the topology-centric, agnostic-backend design; the six stress classes + the P2-BF-1..7 council agenda. |
| [PASS3-USECASE-REGISTER.md](./PASS3-USECASE-REGISTER.md) | **Pass 3 — the enumerated, cited use-case register** (~137 UCs, all 7 roadmaps), classified through the four operator lenses (vertical / isolation-testable / topology→backend / event-driven). Surfaces **CB-5..CB-12** (event-stream taxonomy, multi-tenancy, reconciler-scope, …) + objectives O1–O7 + the **revise-the-RFC-entirely** mandate for the Pass-3 council. The invariant evidence base the council re-derives from. |
| [INSULATION-LEDGER.md](./INSULATION-LEDGER.md) | The binding invariants + the **live** insulation board — **updated each time a vertical is carved.** |
| `../context-map.md ## IaC Layer` | The DDD edges between hexagons. |

## Scope

The **IaC layer only**. The `orchestrator-runtime` god-crate cleavage
(`materialization` / `observe` / `memory` / `captain`) is a sibling program,
already ratified in `docs/rfc/RFC-runtime-crate-topology.md` — referenced where
the two collide (the execution↔runtime seam), not re-mapped here.

## The graph is four surfaces, not one document

The markdown here is the **human index**. Reliability comes from binding every
claim to a **machine check** that already exists in agentry:

| Surface | Role in the graph | Lives in |
|---|---|---|
| **cfdb** | structural truth: per-hexagon fences for dependency direction, no-orphan, no-dead-code. | `.cfdb/queries/*.cypher` |
| **graph-specs** | boundary made enforceable: spec↔code concept-equivalence. **Splitting a megaspec into per-hexagon concept docs *is* drawing the boundary.** | `specs/concepts/`, `specs/dialect.md` |
| **context-map** | DDD edges between hexagons. | `docs/context-map.md` |
| **this manifest** | the node table + the live insulation status. | `HEXAGON-MAP.md`, `INSULATION-LEDGER.md` |

A manifest field that cannot be reduced to a cfdb query or a graph-specs heading
is a claim the graph cannot keep honest — write it as prose context, never as a
status the graph asserts.

## Doctrine anchors

- Splitting discipline (Regime A move vs Regime B re-architecture):
  `docs/safe-splitting-methodology.md`.
- The control loop this feeds: `docs/architectural-control-loop.md`.
- Anti-dead-artifact invariants:
  `docs/rfc/RFC-orchestrator-runtime-cleavage.md ## Anti-dead-artifact invariants`.
- The IaC design corpus: `docs/rfc/RFC-provisioning-bounded-context.md`,
  `RFC-declarative-workloads.md`, `RFC-uniform-workload-members.md`,
  `RFC-topology-reconciler.md`.

> **Pass-1 skeleton + pass-3 re-identification.** The candidate hexagon set is
> provisional; no node is ratified and nothing has been carved. Pass 2 declared
> class-level convergence; the **pass-3 enumerated use-case register**
> ([`PASS3-USECASE-REGISTER.md`](./PASS3-USECASE-REGISTER.md)) re-opened the
> boundaries at the use-case level (CB-5..CB-12, dominated by the event-stream
> taxonomy and multi-tenancy). The Pass-3 council convenes on CB-1..CB-12 against
> objectives O1–O7 **with a standing mandate to revise the RFC entirely** — the
> existing six-hexagon RFC is the strong prior, not a settled constraint.
