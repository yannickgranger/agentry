# RFC: Uniform Workload members — dissolve the `sidecar` concept

> **STATUS: RATIFIED — 3-lens agent-team council UNANIMOUS (ddd + clean-arch + rust-systems),
> 2026-06-20, no contested point.** Revises `RFC-declarative-workloads §4` (the `Batch` model)
> and the per-brief realization. Operator-directed 2026-06-20: *"sidecar concept should be
> gone. What is a sidecar? It's a container. PERIOD."* Council amendments folded into §2 / §4 /
> §5; the deliberation ledger is §7.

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
  thing — and **`primary`**, the **name** of the member that is the run-to-completion unit (its
  exit is the brief outcome; the daemon feeds it the bundle and reads its events). The
  `container` / `sidecars` split is gone. Completion / on-failure describe the **primary's**
  exit; non-primary members are co-scheduled and torn down when the primary completes — that
  is a *property of not being the primary*, not a separate member type. **The split carried
  exactly one invariant** (council, ddd) — "only the primary's exit is the brief outcome;
  non-primary members are torn down on its completion" — and it transfers intact to
  `members` + `primary`, expressed on the abstraction.
- **`ContainerSpec` gains a member identity (`name`)** — unit-scoped, so the primary is
  designated by name and the backend names each member's container deterministically off
  `(unit, member)`.
- **Primary designation is by name (Council Q1 — CLOSED, unanimous):** `BatchSpec.primary` is a
  bare `String` naming a member's `ContainerSpec.name`. Positional (`members[0]`) is rejected —
  fragile on JSON round-trip / reorder with no compiler catch. **`primary` lives on `BatchSpec`,
  NOT on `ContainerSpec`** (council, ddd): "primary" is a `Batch`-aggregate concept, and
  `ContainerSpec` is a value object shared across both `Workload` arms — putting it on the
  container would push a `Batch`-only concept onto a cross-arm value object (a ubiquitous-language
  violation). No newtype — `primary` is unit-scoped by definition.
- **`primary` validity is a domain invariant (council, ddd + rust-systems):** a `BatchSpec`
  whose `primary` names no member is an **invalid aggregate**, caught at **construction**, not at
  render/use time. `BatchSpec` gains a monopolistic validating constructor
  (`new(members, primary) -> Result<Self, …>`) returning a `provisioning-model` domain error
  (a `PrimaryNotFound { name }`-shaped variant), mirroring the `ContainerSpec::from_declared`
  precedent already in the leaf. The render seam always succeeds (it built the members and set
  the primary name itself); the validation fires on malformed **seed JSON deserialization** —
  the right surface.
- **`ServiceSpec`** stays single-`container` — the `sidecar` removal is **`Batch`-scoped**
  (`Service` never had sidecars), so `Service` uniformity is out of scope (Captain-resolved Q2).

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
| `provisioning-model` `BatchSpec` | `container` + `sidecars` → `members: Vec<ContainerSpec>` + `primary: String`; a validating `new(members, primary) -> Result` constructor (primary ∈ member names); the `Completion` enum doc comment "non-sidecar members" → "non-primary members" (council, ddd) |
| `provisioning-model` `ContainerSpec` | gains a unit-scoped `name` member identity (threaded through the private fields + `from_declared` + `to_declared`) |
| `provisioning-model` `DeclaredContainerSpec` | **gains `name`** — the sole wire-in carrier for `ContainerSpec`; the hand-written `Deserialize` routes through it and `to_declared` projects back to it, so **without this the `name` silently fails to round-trip (no compiler error)** (council, rust-systems + ddd — the cascade gap) |
| `provisioning-model` domain error | a `PrimaryNotFound { name }`-shaped variant for the `BatchSpec` constructor's `Result` |
| `provisioning::render` | substitute role members into `members`; set `primary` to the agent member's name; drop the `sidecars` mapping (render always constructs a valid `BatchSpec`) |
| `orchestrator-types` `AgentRole.sidecars` | → uniform member declaration (the role declares its non-primary members without the `sidecar` name); wire-additive (`#[serde(default)]`, no `deny_unknown_fields`) so a `#[serde(rename/alias)]` transition is allowed, but `seed/roles/coder-claude-agentry-v1.json` co-changes in the same PR (S4 wire-break precedent) |
| `orchestrator-runtime` realization | delete `reconcile_declared_sidecars` / `spawn_declared_sidecar` / `await_sidecar_ready` / `declared_sidecar_name`; one uniform member-realization path (`container_base_args` is **already** the uniform `ContainerSpec`→argv mapping — council, clean-arch; the caller adds only the interaction flag, `-i` primary / `-d` co-scheduled, after the shared base); bundle/events to the `primary` member only. **The MCP-`initialize` POST readiness (`await_http_ready`/`http_mcp_ready`) is the `Http` probe's realization and is preserved as-is**; if a future non-MCP member needs plain-GET readiness, `ContainerProbe::Http` gains a `method` discriminant **then**, not now (council, clean-arch) |
| `orchestrator-types` events | rename/retire `sidecar`-named events to member-neutral vocabulary |
| `provisioning-podman`, `provisioning` W2 prose | re-word `sidecar` references to "member" |
| specs: `provisioning.md`, `registry.md`, `spawner.md`, `review.md`, `ra_query.md`, `brief_retry_budget.md`, `precommit_callers_gate.md` | retire `sidecar` concept prose → member vocabulary |
| `seed/roles/coder-claude-agentry-v1.json` | the ra-query container declared as a member, not a `sidecar` |
| fences (`.cfdb/`, `arch-check.sh`) | a fence that bans re-introducing a `sidecar` member-kind / bespoke spawn path, landing with the deletion that makes it expressible |

## 5. Question resolutions

- **Q1 — primary designation — CLOSED (council, unanimous):** by name — `BatchSpec.primary: String`
  naming a member's `ContainerSpec.name`, on the `Batch` aggregate, validated at construction.
  Folded into §2.
- **Q2 — `Service` uniformity — RESOLVED (Captain):** out of scope. The dissolve is `Batch`-scoped
  (`Service` never had sidecars); `ServiceSpec` stays single-`container`. A separate concern if
  ever pursued.
- **Q3 — readiness precision — RESOLVED (council):** the MCP-`initialize` POST is the `Http`
  probe's realization, preserved as-is (the #2004 fix); a `ContainerProbe::Http` `method`
  discriminant is added only when a future non-MCP member needs plain-GET. Folded into §4.
- **Q4 — seed wire migration — RESOLVED (Captain):** data edit + reseed; the seed JSON
  co-changes in the same PR as the model rename (S4 precedent). Folded into §4.
- **Q5 — staging — RESOLVED (Captain):** **two slices.** Slice A (declarative): the `provisioning-model`
  model change (`members` / `primary` / `ContainerSpec.name` / `DeclaredContainerSpec.name` /
  validating constructor / `Completion` doc), `provisioning::render`, `AgentRole` field, the seed
  JSON, and the spec transcription — landing with graph-specs/arch-check green. Slice B
  (realization): delete the bespoke `orchestrator-runtime` sidecar path and route every member
  through the one uniform path with bundle/events to `primary`. The realization delete is hot-path
  and complexity-sensitive (the `dispatch` 14/15 history), so it is isolated from the declarative
  change.

## 6. Distinct-from (no homonym left behind)

- **`member`** (this RFC — a container of a workload unit) introduces **no homonym** (council, ddd):
  the existing spec uses sit in non-colliding registers — provisioning prose for "container member",
  housekeeping prose for "crate member", and `orchestration.md`'s "membership" (brief-lineage, a
  separate domain). It is the provisioning-model term for "a `ContainerSpec` in a `Workload`", a
  renaming within Provisioning's existing `Workload` aggregate — not a new bounded context.

## 7. Council ledger — 3-lens agent-team, 2026-06-20 (UNANIMOUS RATIFY-WITH-AMENDMENTS)

Lenses: **ddd**, **clean-arch**, **rust-systems** (agent teams, mailbox + shared task list).
Scope fenced to the spec/RFC-grade decisions (C1 model soundness, C2 cascade/homonym, C3 primary
designation); the impl details (Q2–Q5) were Captain-resolved per *"councils are for spec/RFC
decisions, not impl details."*

| Item | Verdict |
|---|---|
| **C1 — uniform members + primary** | **RATIFY, unanimous.** The `container`/`sidecars` split was a *field-identity encoding of a role distinction, not a type distinction* (both held `ContainerSpec`); dissolving to `members` + `primary` loses no aggregate invariant. No member-kind enum (would re-introduce the concept). `container_base_args` is already the uniform realization path (clean-arch). |
| **C2 — cascade + homonym** | **RATIFY with amendments.** No homonym on `member` (ddd). One cascade gap, unanimous: `DeclaredContainerSpec` must also gain `name` or it silently fails to round-trip (rust-systems + ddd). Plus the `Completion` doc fix and the MCP-readiness assumption note (clean-arch). All folded into §4. |
| **C3 — primary designation** | **RATIFY: by name, unanimous.** `BatchSpec.primary: String`; positional rejected. `primary` on `BatchSpec` not `ContainerSpec` — ubiquitous-language (ddd). Validity is a domain invariant enforced by a `Result`-returning `BatchSpec` constructor (`PrimaryNotFound`), firing on malformed seed deserialization, not at render (rust-systems + clean-arch). |

No contested point across any lens. The four required amendments (Completion doc; `DeclaredContainerSpec`
gains `name`; MCP-readiness assumption note; by-name primary + validating constructor) are folded into
§2 / §4. Ratified for transcription (slice A) + realization (slice B).
