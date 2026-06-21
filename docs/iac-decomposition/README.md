# IaC decomposition — the hexagon knowledge graph

The IaC layer (`provisioning*`, `execution-podman`, and the to-be topology
reconciler) was built as a **horizontal "burger"**: a verify *battery* whose
modules are named by phase-letter (`r1 r2 r3 n1 m1 u1 i1 i2 d1`), a single
`provisioning/src/lib.rs` (1013 lines) that fuses four bounded contexts, and two
megaspecs (`provisioning.md`, 50 `##` headings; `spawner.md`, Spawner + Executor
+ adapter + trace-writer) that keep the megacrates legitimate under graph-specs.

This directory is the **durable knowledge graph** for re-mapping that layer into
**vertical hexagons** — concepts that each own their full vertical (rule +
observe + converge) behind one port the rest of the system can bisect at — and
for **insulating them one at a time without ever leaving dead code or orphan
abstractions**.

## Scope

The **IaC layer only**: `provisioning-model`, `provisioning`,
`provisioning-podman`, `provisioning-secrets`, `provisioning-cli`,
`execution-podman`, and the topology-reconciler drafts. The
`orchestrator-runtime` god-crate cleavage (`materialization` / `observe` /
`memory` / `captain`) is a **sibling program**, already ratified in
`docs/rfc/RFC-runtime-crate-topology.md` — referenced where the two collide
(the execution↔runtime seam), not re-mapped here.

## The graph is four surfaces, not one document

The markdown here is the **human index**. Reliability comes from binding every
claim in it to a **machine check** that already exists in agentry:

| Surface | Role in the graph | Lives in |
|---|---|---|
| **cfdb** | structural truth: qnames, kinds, call/dep edges. Per-hexagon fences enforce dependency direction, no-orphan, no-dead-code. | `.cfdb/queries/*.cypher` |
| **graph-specs** | boundary made enforceable: spec↔code concept-equivalence. **Splitting a megaspec into per-hexagon concept docs *is* drawing the boundary.** | `specs/concepts/`, `specs/dialect.md` |
| **context-map** | DDD edges between hexagons (published-language / conformist / ACL / shared-kernel). | `docs/context-map.md` |
| **this manifest** | the node table: each hexagon's ports, adapters, pure domain, vertical memberships, **insulation state**, **isolation-test status**, **planned fence**. | `HEXAGON-MAP.md`, `INSULATION-LEDGER.md` |

A manifest field that cannot be reduced to a cfdb query or a graph-specs heading
is a claim the graph cannot keep honest — write it as prose context, never as a
status the graph asserts.

## Method — recursive multi-pass + council

Per-pass status is tracked in `HEXAGON-MAP.md` (the node `status` column) and
`INSULATION-LEDGER.md` (the insulation board).

- **Pass 1 — Captain grounding + first-pass candidate map.** This skeleton.
- **Pass 2 — Lens fan-out** (isolated reads): `clean-arch`, `ddd-specialist`,
  `rust-systems`, `solid-architect` each re-derive + score the boundaries and
  flag the contested ones.
- **Pass 3 — Council** (§2b agent-team) **on the contested boundaries only**
  (see `HEXAGON-MAP.md` ## Contested-boundary register). Teammates challenge →
  refute → converge; emit a ratified boundary + contested-item ledger; wound
  down at convergence.
- **Pass 4 — Transcribe** the ratified map into the enforced layer: split the
  megaspecs into per-hexagon concept docs, land the cfdb fences, fill this
  manifest. Captain-direct (intent layer; feature branch → PR vs `develop`).
- **Pass 5+ — Insulate one hexagon at a time** (`INSULATION-LEDGER.md`):
  reap → carve-by-move → isolation tests → fence.

## Doctrine anchors

- Splitting discipline (Regime A behaviour-neutral move vs Regime B
  re-architecture): `docs/safe-splitting-methodology.md`.
- The control loop this feeds: `docs/architectural-control-loop.md`.
- Anti-dead-artifact invariants: `docs/rfc/RFC-orchestrator-runtime-cleavage.md`
  ## Anti-dead-artifact invariants.
- The IaC design corpus: `docs/rfc/RFC-provisioning-bounded-context.md`,
  `RFC-declarative-workloads.md`, `RFC-uniform-workload-members.md`,
  `RFC-topology-reconciler.md`.
- IaC = **declare** the desired state as data; every container is just a
  declared container; podman is **one** `Executor` adapter, never the
  architecture (`feedback_no_hardcoded_podman_default`,
  `feedback_iac_declare_dont_express`).

> **This is a Pass-1 skeleton.** The candidate hexagon set is provisional;
> granularity (`#4`/`#5`, `#6`/`#7`) is deferred to the Pass-3 council. No node
> here is ratified, and nothing has been carved.
