# Provisioning

The bounded context that owns *the operational lifecycle envelope,
`redeploy → merged`, that must be provably **whole** — a deep behavioural
verify battery plus observable events over a durable execution environment —
expressed infra-agnostic (podman today; K3s / nomad tomorrow) and
forge-agnostic, as declarative data reconciled against declared state*. It
**assembles and verifies** the per-brief execution environment at bootstrap /
redeploy / spawn, *before* work runs. It owns no valuation and no running-state
repair (see *Distinct from*).

`provisioning-model` is the innermost domain-model layer of this context: pure
declarative desired-state value objects, ZERO logic, a pure leaf with ZERO
workspace-crate dependencies. The compiler-enforced crate boundary IS the
separation of concerns — nothing flows into it. `orchestrator-types` (the
shared kernel) gains one edge down to `provisioning-model`; the engine and the
podman adapter sit above. The arrow points up only: **daemon → provisioning**,
never the reverse.

`provisioning-model` is a **separate leaf crate, NOT a second shared kernel** —
`shared_kernel.md` is scoped to `Ts` + `VersionedRef` (cross-*every*-context
primitives), whereas the provisioning desired-state types have a narrow
consumer set (the adapter + the spawner), so a new bounded context's types
default to a separate crate rather than a fold into `orchestrator-types`.

#### Distinct from

- **Distinct from the *intelligence substrate*** — that is the **Fleet
  Valuation** plane: it turns terminal `BriefOutcome` into ranked priors.
  Provisioning owns no valuation and no `BriefOutcome`; it assembles and
  verifies the execution environment. They share only the word.
- **Distinct from the *Reconciler*** (`SubstrateProbe`, a single
  container-liveness read). The Reconciler continuously repairs *running state*
  of an in-flight brief; Provisioning runs at the **other end of the
  lifecycle** — at bootstrap / redeploy / spawn, before work runs, verifying the
  environment is correctly *assembled*.
- **Distinct from the context name vs the backend selector** — `SubstrateClass`
  is the *backend selector* (podman / docker / lxc / ssh / vm). It is a member
  of the provisioning model, not the context's name. The context is named
  *Provisioning* precisely because the word "substrate" carries several
  already-owned meanings.

## SubstrateClass

Where an agent runs: Podman, Docker, LXC, SSH, or VM; picked per role (today
only the Podman path exists). A pure value object of the provisioning model.
(Distinct from the context name — see *Distinct from*.)

## MountSpec

A host→container bind mount on a role, optionally read-only. Used by Claude-Max
roles to bring the `claude` binary and credentials into the container without
baking them into an image. A pure value object of the provisioning model.
