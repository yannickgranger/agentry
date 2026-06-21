# IaC decomposition methodology — from horizontal burger to vertical hexagons

This is the **how** of the IaC decomposition program. It is the single priority
before the fleet can be revived (CLAUDE.md ## IaC decomposition). Read this
first; the live status is the [insulation ledger](./INSULATION-LEDGER.md).

## Why this gates the fleet

The fleet spawns **through** the IaC substrate — provisioning the substrate,
baking images, rendering workloads, executing and spawning agents. That
substrate was built as a **horizontal "burger"**: layers, not concepts.

- `provisioning/` modules named by phase-letter — `r1 r2 r3 n1 m1 u1 i1 i2 d1` —
  a horizontal verify **battery** ("all the checks" in one place).
- one 1013-line `provisioning/src/lib.rs` fusing **four** bounded contexts
  (Image, Substrate-Provision, Substrate-Verify, Secrets).
- two megaspecs (`provisioning.md`, 50 `##` headings; `spawner.md`, Spawner +
  Executor + adapter + trace-writer) that keep the megacrates legitimate under
  graph-specs.

A burger is not "ugly but working" — it is **un-modifiable**. Every brief that
touches that surface pays a tax: you cannot change one concept without reading
all of them, and you cannot test one concept in isolation because none is
isolated. **Clean architecture here is the operational reality of every future
modification — changeability — not an aesthetic.** Until the IaC layer is
decomposed into hexagons that can each be changed and tested alone, reviving the
fleet means reviving it on a substrate no one can safely evolve. That is why
this is the gate.

## What we are moving FROM and TO

| | Horizontal burger (from) | Vertical hexagons (to) |
|---|---|---|
| **Unit** | the *layer* ("all verify", "all converge") | the *concept* (Redis, Image, Execution, …) |
| **Cohesion** | by technical phase | by what changes together |
| **Code shape** | fused crates, one megafile | one crate/module per hexagon, port ⊥ adapter |
| **Spec shape** | one megaspec, 50 headings | one concept doc per hexagon |
| **Testability** | nothing isolatable | each hexagon bisect-testable alone |
| **Behaviour** | a vertical scattered across layers | a vertical = a workflow threading hexagons |

## The three terms (ubiquitous language for this program)

- **Hexagon** — a bounded context that owns its full vertical (its *rule* + its
  *observe* + its *converge*) behind **one port**. Podman is one adapter behind
  that port, never the architecture (`feedback_no_hardcoded_podman_default`).
- **Vertical slice / workflow** — an end-to-end behaviour (`provisioning up`,
  `redeploy`, spawn-an-agent, reconcile-topology, verify-fleet) that threads
  several hexagons. It is composed at the **binary** (the composition root) from
  hexagon ports — never a god-function. The
  [incidence matrix](./HEXAGON-MAP.md) records which workflow touches which
  hexagon.
- **Testable sub-context** — a hexagon whose port is load-bearing enough that
  you can **bisect at it**: fake the port to test the domain rule with no infra,
  and contract-test the fake **and** the real adapter together (§6 Double
  Faithfulness). Bisect-ability *is* the acceptance criterion for "insulated";
  where you cannot bisect, the port is a veneer over legacy, not a hexagon yet.

## The graph that keeps it honest

The knowledge is **not** a document we hope stays accurate — it is four surfaces,
three of them machine-enforced (full detail in [README](./README.md)):

1. **cfdb** — per-hexagon fences (dependency direction, no-orphan, no-dead-code).
2. **graph-specs** — splitting a megaspec into per-hexagon concept docs *is*
   drawing the boundary; it then forbids orphan abstractions forever.
3. **`docs/context-map.md`** — the edges between hexagons.
4. **the manifest + ledger** here — the node table + the live status.

## How we get there — the recursive multi-pass

Mapping is done by recursion, not one shot (the boundaries are contested and the
author is blind to their own assumptions):

- **Pass 1 — grounding + candidate map.** Captain reads the tree + RFC corpus,
  drafts the [candidate hexagon map](./HEXAGON-MAP.md). *(landed)*
- **Pass 2 — lens fan-out.** `clean-arch`, `ddd-specialist`, `rust-systems`,
  `solid-architect` independently score the boundaries and flag the contested
  ones.
- **Pass 3 — council** (agent-team, §2b) on the **contested boundaries only**
  ([register CB-1..CB-4](./HEXAGON-MAP.md) — layer-vs-resource,
  spawn-vs-service, reconciler-as-context). Challenge → refute → converge; emit
  a ratified boundary + contested-item ledger; wound down at convergence.
- **Pass 4 — transcribe** the ratified map into the enforced layer (split the
  megaspecs, land the cfdb fences, fill the manifest).
- **Pass 5+ — insulate** one hexagon at a time (below).

## How we insulate one hexagon — the per-vertical loop

This is the loop run **once per hexagon**, easiest-first, and recorded in the
[insulation ledger](./INSULATION-LEDGER.md) each time. Its five invariants are
binding (the ledger states them mechanically); in short:

1. **Reap first** — remove dead code in the hexagon's territory before the carve,
   so the graph never catalogs a corpse.
2. **Carve by MOVE, not COPY** — behaviour-neutral relocation (Regime A,
   `docs/safe-splitting-methodology.md`); zero new abstractions, zero recreation;
   verified by cfdb diff + graph-specs `0 violations` either side.
3. **Add isolation tests** — a peer `tests/` crate faking the port + a contract
   test over fake **and** real adapter.
4. **Fence** — the dependency-direction cfdb rule lands in the same PR, one rule,
   zero existing violations, no baseline.

A step that cannot satisfy all of these is not an insulation — it is a
re-architecture (Regime B) and goes through its own RFC + council first.

## Doctrine constraints (binding throughout)

- **Captain-direct, no fleet.** The fleet spawns through the substrate being
  migrated — dispatching IaC self-work is circular. Captain hand-codes each
  carve (feature branch → PR vs `develop`); no `just redeploy` to validate
  (`feedback_no_fleet_during_iac`, `feedback_no_just_redeploy_fleet_infra`).
- **Declare, don't express.** Every container is a declared container; the move
  is to dissolve a bespoke concept into the one generic path, never reproduce the
  legacy spawn path (`feedback_iac_declare_dont_express`).
- **No dead code, no orphan abstraction — mechanically.** Not a promise; a cfdb
  + graph-specs invariant on every PR.

## Exit condition

Every IaC hexagon `insulated` on the ledger board (carved + isolation-tested +
fenced), the megaspecs split into per-hexagon concept docs, the per-hexagon
fences green. At that point the substrate is a set of small, modifiable,
independently-tested sub-contexts — and **the fleet can be revived on it.**
