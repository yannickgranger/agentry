---
status: draft
source_rfc: docs/rfc/RFC-role-classification-inversion.md
code_landing_pr: null
promote_into: specs/concepts/brief_contract.md
# Promote by FOLDING the `## AnchorKind` H2 below into
# specs/concepts/brief_contract.md, immediately after `## AssertionAnchor`,
# in the SAME PR that lands `pub enum AnchorKind` (slice S1, #1624). Do NOT
# git-mv to a standalone concept doc: AnchorKind is owned by the
# brief-contract bounded context, not its own context.
---

# Anchor kind

> Draft holding the `## AnchorKind` concept the role-classification-inversion
> RFC (`docs/rfc/RFC-role-classification-inversion.md`) introduces. It lives
> here, gate-ignored (`specs/dialect.md ### Drafts`), so the spec pre-exists
> the slice without imposing a premature code obligation; S1 promotes the
> `## AnchorKind` section into `brief_contract.md` together with the type.

## AnchorKind

The payload-free discriminant of `AssertionAnchor` — `Cfdb | SpecConcept |
Behavior`, one variant per anchor form, carrying no fields.
`AssertionAnchor::kind(&self) -> AnchorKind` is the **single source of
truth**: the exhaustive match means a fourth anchor form cannot be added
without extending `AnchorKind` in lockstep, so no parallel role/kind taxonomy
can drift from the anchor set — the defect this RFC drains, a hand-maintained
`role_kind` string catalog living in the most-stable core crate.

Its `#[serde(rename_all = "snake_case")]` variant names MUST equal
`AssertionAnchor`'s `#[serde(tag = "kind")]` values — `cfdb` / `spec_concept`
/ `behavior` — so a role's `verified_anchor_kinds: ["behavior"]` in seed JSON
round-trips against the kind a `Behavior` anchor reports. A manual enum, NOT a
`strum` derive: a proc-macro in the core crate is graph-specs-invisible and
drags a derive dependency into the crate that must stay maximally stable.

- depends on: AssertionAnchor

Consumers: `AgentRole.verified_anchor_kinds` (a role declares which kinds it
verifies — `registry.md ## AgentRole`); `TaskShape::required_anchor_kinds`
(the kinds a brief shape requires coverage for — `brief_classification.md ##
TaskShape`); the intake anchor-coverage gate (`intake_validation.md ##
IntakeError`, `TopologyMissingVerifier`).

**Distinct from** (homonyms the RFC §8 calls out):

- a tool/permit **capability** (`permits.md`; the `spawner.md` envelope) —
  that is what a role MAY DO, not which anchor form it verifies.
- the `verifies` family (`verifies_brief_id`, `verifier_dol_runner`).
- there is deliberately **no type named `RoleKind`**: "kind" already names
  `TaskShape`, `ValidatorPipeline`, the serde `tag`, and the retired
  `role_kind` fn; and `RoleSpec.role_kind: RoleRef` is a live, unrelated
  homonym field. `AnchorKind` must not collide with any of them.
