# RFC: Uniform Workload members — dissolve the `sidecar` concept

> **STATUS: DRAFT — for council ratification.** Revises `RFC-declarative-workloads §4`
> (the `Batch` model) and the per-brief realization. Operator-directed 2026-06-20:
> *"sidecar concept should be gone. What is a sidecar? It's a container. PERIOD."*

## 0. Summary

A `Batch` is **N uniform declared container members**. One member is the **primary** —
the run-to-completion unit the daemon feeds the brief bundle to and reads agent events
from. That designation is the **only** per-member distinction, and it is *interaction*,
not realization or type. The word **`sidecar` leaves the model, the role, the realization,
the events, and the specs entirely.**

This completes the dissolve `RFC-declarative-workloads §8` began. §8 removed the bespoke
`SidecarSpec` *type* (landed, S4) and declared "a sidecar is a member `ContainerSpec` of a
`Batch`" — but it kept the concept alive in three places the operator's directive now
retires: the **`BatchSpec.container` + `BatchSpec.sidecars` split**, the **`AgentRole.sidecars`
field**, and the **bespoke realization path** (`reconcile_declared_sidecars` /
`spawn_declared_sidecar` / `await_sidecar_ready` / `declared_sidecar_name`). A member that is
"co-scheduled infrastructure" is still just a container; modelling it as a distinct field and
realizing it through a distinct code path is the exact *concrete-not-dissolved-into-abstraction*
drift the doctrine names (`feedback_iac_declare_dont_express`).

## 1. Motivation — the concept is residual concrete

The dissolve doctrine: **name the abstraction first; the concrete is one instance of it.**
The abstraction is **a container member of a unit**. "Sidecar" is not a kind of member — it
is a member that happens not to be the one the daemon talks to. Keeping it first-class:

- **splits the model** (`container` vs `sidecars`) so per-member invariants and realization
  diverge where they should be uniform;
- **forks realization** — the primary is realized by `build_run_command`, the sidecars by
  `spawn_declared_sidecar` + a bespoke `await_sidecar_ready` readiness loop. Two paths to run
  one thing (a declared `ContainerSpec`) is the split-brain the "uniform realization across
  members" rule forbids;
- **leaks the word** into the role (`AgentRole.sidecars`), the events, and eight specs.

The RFC's own §8 intent ("a sidecar is a member `ContainerSpec`") is faithfully *completed*
by removing the residual split, not contradicted.

## 2. The model revision (`RFC-declarative-workloads §4` superseded)

`BatchSpec` becomes a **uniform member list plus a primary designation**:

- A `Batch` carries **`members`** — a list of `ContainerSpec`, every entry the same kind of
  thing — and a **primary designation** identifying which member is the run-to-completion unit
  (its exit is the brief outcome; the daemon feeds it the bundle and reads its events). The
  `container` / `sidecars` split is gone. Completion / on-failure describe the **primary's**
  exit; non-primary members are co-scheduled and torn down when the primary completes — that
  is a *property of not being the primary*, not a separate member type.
- **`ContainerSpec` gains a member identity (`name`)** — unit-scoped, so the primary can be
  designated by name and the backend can name each member's container deterministically off
  `(unit, member)`. (Council Q1: designation by member `name` vs positional `members[0]`.)
- **`ServiceSpec`** (the standing arm) carries the same uniform `members` shape for symmetry,
  or stays single-`container` if the council judges the substrate Services (single-container
  redis / meili) do not benefit (Council Q2). The `sidecar` removal is `Batch`-scoped
  regardless — `Service` never had sidecars.

The realization is **uniform**: the backend renders **each** member's declared
`ContainerSpec` (image / env / volume_mounts / command / ports / probes) into a container
through **one** generic path. There is no member-kind branch.

## 3. The realization dissolve (the bespoke path retired, not reconciled)

The per-brief realization currently forks:
- **primary** → `render` → `build_run_command(batch.container)` → `spawn_and_feed` (bundle) →
  `pump_events`;
- **sidecars** → `reconcile_declared_sidecars` → `spawn_declared_sidecar` →
  `await_sidecar_ready` (a bespoke MCP-readiness loop).

The dissolve: **one generic "realize a declared `ContainerSpec` → run a container" path**,
applied to every member. The **only** thing the primary gets that others do not is the
**interaction**: the daemon feeds it the brief bundle on stdin and reads agent events from its
stdout. Readiness is a **uniform per-member property** — a member's declared `ContainerProbe`
is awaited the same way for any member, primary or not (the W2 verify the
`ReadinessProbe` port already models). `reconcile_declared_sidecars`,
`spawn_declared_sidecar`, `await_sidecar_ready`, and `declared_sidecar_name` are **deleted**,
their behaviour absorbed into the uniform member loop + the existing readiness primitive — the
legacy path is **retired, not reproduced** (`feedback_iac_declare_dont_express`: "reproduce
`build_run_command` / big risky rewrite is the bias"; the realizer is a thin declared-fields →
container mapping, not a port of the imperative role-reading logic).

## 4. Cascade — every surface the dissolve touches (supersession ledger)

| Surface | Change |
|---|---|
| `provisioning-model` `BatchSpec` | `container` + `sidecars` → `members` + primary designation; `ContainerSpec` gains `name` |
| `provisioning::render` | substitute role members into `members`; designate the agent member primary; drop the `sidecars` mapping |
| `orchestrator-types` `AgentRole.sidecars` | → uniform member declaration (the role declares its non-primary members without the `sidecar` name) |
| `orchestrator-runtime` realization | delete `reconcile_declared_sidecars` / `spawn_declared_sidecar` / `await_sidecar_ready` / `declared_sidecar_name`; one uniform member-realization path; bundle/events to the primary only |
| `orchestrator-types` events | rename/retire `sidecar`-named events to member-neutral vocabulary |
| `provisioning-podman`, `provisioning` W2 prose | re-word `sidecar` references to "member" |
| specs: `provisioning.md`, `registry.md`, `spawner.md`, `review.md`, `ra_query.md`, `brief_retry_budget.md`, `precommit_callers_gate.md` | retire `sidecar` concept prose → member vocabulary |
| `seed/roles/coder-claude-agentry-v1.json` | the ra-query container declared as a member, not a `sidecar` |
| fences (`.cfdb/`, `arch-check.sh`) | a fence that bans re-introducing a `sidecar` member-kind / bespoke spawn path, landing with the deletion that makes it expressible |

## 5. Open questions for the council

- **Q1 — primary designation:** member `name` + `BatchSpec.primary: name` (explicit, DDD-clean)
  vs positional (`members[0]` by invariant). Recommendation: by name.
- **Q2 — `Service` uniformity:** does `ServiceSpec` also adopt `members`, or stay
  single-`container`? (The substrate Services are single-container.)
- **Q3 — readiness uniformity:** the bespoke `await_sidecar_ready` does an MCP-`initialize`
  POST (more precise than a generic GET). Confirm the uniform member-readiness primitive keeps
  that precision (the #2004 fix) for any member declaring an `Http{path}` probe.
- **Q4 — seed/role wire migration:** the `coder-claude-agentry-v1` role JSON carries a
  `sidecars` array; the rename is a data edit + reseed (the model's `#[serde(deny_unknown_fields)]`
  forces the JSON to co-change in the same PR — the S4 wire-break precedent).
- **Q5 — staging:** model+render (declarative) first, realization (delete bespoke path) second,
  or one slice? The realization delete is hot-path and complexity-sensitive (`dispatch` history).

## 6. Distinct-from (no homonym left behind)

- **`member`** (this RFC — a container of a workload unit) is distinct from the daemon's
  agent/role vocabulary and from cluster "member" usages; it is the provisioning-model term for
  "a `ContainerSpec` in a `Workload`."
- The dissolve removes a concept; it introduces no new bounded context. `member` is a renaming
  within Provisioning's existing `Workload` aggregate, not a new owner.
