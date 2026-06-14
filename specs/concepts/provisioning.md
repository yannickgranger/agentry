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

#### Operational invariants

- **INV-provisioning-no-runtime-dep:** no `provisioning*` crate depends on the
  daemon crates — `orchestrator-runtime`, `orchestrator-observe`,
  `orchestrator-fsm`, `orchestrator-memory`, `agentry-role-runtime`.
  `orchestrator-types` (the shared-kernel leaf) is the one legal workspace
  dependency; the arrow points up only (daemon → provisioning). [enforced-by:
  the provisioning dependency-direction fence in `scripts/arch-check.sh` — a
  Cargo-level grep, since cfdb models code symbols, not crate-dependency edges;
  retire-when: never (structural)].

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

## ImageRef

The pinned identity of a container image on the substrate side: a `name` plus an
optional pinned content `Digest`. A pure value object of the provisioning model.
Replaces the bare `String` that `AgentRole.image` carried — the role now
declares *which* image by name and, when pinned, *exactly which build* by
digest. "Rebuild for security patches" is an explicit op that builds, mints a
new `Digest`, and commits it; redeploy reconciles to the pinned digests.

**R4 (REUSED from `RFC-orchestration-substrate`):** `ImageRef` lives ONLY on the
substrate / `AgentRole` side. It MUST NOT appear on the domain `RoleSpec`
(image-free by construction — the backend resolves the image from `role_kind`),
covered by the existing `arch-ban-execution-tokens-outside-executor` fence
(`spawner.md`).

**Wire-compatibility invariant (load-bearing for behaviour-neutrality).**
`AgentRole.image` keeps its existing **bare-string** JSON form: an `ImageRef`
with no digest serialises to, and deserialises from, the plain image-name
string. Every `seed/roles/*.json` and every persisted role record carries
`image` as a string today, and roles are re-serialised on save — so the
round-trip MUST be lossless in both directions for the digest-absent case. The
digest is **additive**: it appears in the serialised form only when present (the
OCI `name@algorithm:hex` convention is the natural carrier; the coder owns the
exact representation). Today every role is digest-absent, so this slice is
behaviour-neutral on the wire.

## Digest

A pinned **content digest** — the content-addressed identity of an image build,
in the registry `algorithm:hex` form (`sha256:` followed by a 64-character
lowercase hex string today). A pure value object of the provisioning model:
**immutable, equality-by-value, and self-validating** — a `Digest` can only come
into being from a well-formed `algorithm:hex` string; a malformed input yields
no `Digest` (never a half-constructed one), so any `Digest` in hand is a valid
one. It exposes its algorithm and hex parts for callers that need them and
serialises back to the bare `algorithm:hex` string. The model surface stays
exactly `ImageRef` + `Digest`: the validation outcome is expressed without a
separate public error type (a malformed parse simply produces no value). Used
only as `ImageRef.digest: Option<Digest>` — `None` for the name-pinned
image-classes of today, minted and committed by the Image phase (Phase 2,
RFC §5).
