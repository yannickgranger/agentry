---
status: ratified
code_landing_pr: "#1683"
council: ratified 2026-06-08 (RFC-officer-circle-and-reconciliation-loop, PR #1665; C-12 successor disagreement-unit)
rfc: docs/rfc/RFC-officer-circle-and-reconciliation-loop.md
---

# Spec slice reference

The lifecycle bounded context's *position-free disagreement key*: the way a
coder's disagreement names the spec-section it could not realize, with no
operation and no code position attached. Promoted from `specs/drafts/` by the
slice that lands the `SpecSliceRef` pub type (#1668). It rides on
`brief_lifecycle.md ## DisagreementSummary` (the `spec_ref` field), and the
`CoderDisagreed → OperatorDecision → CaptainAccepted | CaptainRejected` spine
is unchanged in shape — only the *object* of the dispute moves from a verb to
a spec-section.

## SpecSliceRef

The position-free key by which a coder's disagreement names the spec-section
it could not realize. A `SpecSliceRef` is a reference to a spec-section — a
concept-doc (`concept_doc`) and a heading (`heading`) — and nothing lower: no
file, no line, no expression. It is the successor to the retired verb as the
disagreement key, and it is position-free by construction: it names a spec
artifact the spec owner authored, never a code position the captain would be
guessing.

The disagreement spine is unchanged in shape. `lifecycle::DisagreementSummary`
carries a `spec_ref`, and the `CoderDisagreed → OperatorDecision →
CaptainAccepted | CaptainRejected` transitions stand as before. What the
`SpecSliceRef` changes is the *object* of the dispute: the coder's
disagreement names the spec-section it could not realize, and the captain's
decision is whether that section was correctly authored (accept: the spec was
wrong and reconciles) or whether the coder must realize it (reject). The
dispute is at the intent layer, where the captain's authority actually sits —
not over a `file:line` it is structurally distant from.

**Distinct from**: the retired verb (`CREATE | UPDATE | REPLACE | DELETE |
MOVE`) — an operation-bearing key that pre-decided the transformation; a
`file:line` — the forbidden position. A `SpecSliceRef` carries neither an
operation nor a position; it carries only *which concept* the dispute is about.
