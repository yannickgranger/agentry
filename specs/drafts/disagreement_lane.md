---
status: draft
code_landing_pr: null
spec: specs/concepts/agent_contract.md #### Two-lane disagreement resolution (merged PR #1741)
---

# Disagreement lane (draft — promotes into `agent_contract.md`)

Draft for the lane discriminator on the disagreement resolution record
(#1741). The realizing slice promotes the `## DisagreementLane` heading
below into `specs/concepts/agent_contract.md` WITH the new pub type (the
heading is hard-coupled to the type per `dialect.md`); the lane semantics
prose already lives in `agent_contract.md #### Two-lane disagreement
resolution`.

## DisagreementLane

The lane a coder disagreement resolved through — the wire-level
discriminator on `DisagreementSummary` realizing the two-lane contract
(`agent_contract.md #### Two-lane disagreement resolution`):

- **`GroundedSelfAdjudication`** — an enforced authority (a
  `specs/concepts/` heading, a fence, an acceptance criterion, or the
  brief's own coherent majority against one stale clause) decided the
  tension; the coder resolved toward it and shipped. In this lane
  `spec_ref` is **MANDATORY and non-null** — the citation of the deciding
  authority. An ungrounded record (no citable authority) is invalid in
  this lane by construction; the reviewer verifies post-hoc that the
  cited authority actually adjudicates the tension, and a non-adjudicating
  citation is a Blocker.
- **`Park`** — no enforced authority resolves the tension (genuine intent
  ambiguity); the record rides the existing
  `CoderDisagreed → operator_decision` park unchanged.

The discriminator is the citation, not the coder's judgment: no citable
enforced authority means no lane-1 resolution — park.

Maps to `pub enum DisagreementLane`.
