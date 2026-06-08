---
status: draft
code_landing_pr: null
council: ratified 2026-06-08 (RFC-officer-circle-and-reconciliation-loop, PR #1665; C-1 operator-ratified as a distinct concept over the mode dissent)
rfc: docs/rfc/RFC-officer-circle-and-reconciliation-loop.md
---

# Council

The bounded context that owns *the design-quality government of the
spec-authoring fleet*. A `Council` is the standing, multi-lens body whose
remit is the **design forms** of architecture, quality, efficiency, and
bounded-context integrity — context structure, dependency direction,
abstraction granularity, whether a concept graph structurally entails an
expensive collaboration protocol. Its members are lens-roles (ddd,
clean-arch, solid, rust-systems). Quality here is a property designed in,
not reviewed in: the design is settled at the council, before the spec
freezes, so the downstream reviewer tier carries only fidelity-to-an-
already-sound-design, never the soundness question itself.

The *implementation forms* of those properties — return shapes, visibility,
unwraps, clone-in-a-loop — are outside the `Council`'s remit. They are the
province of the fences (`cfdb` / `graph-specs` / `clippy`) and the coder, to
the degree a fence exists for them. An implementation detail inside a council
is the drift this boundary exists against.

**Distinct from** (written at birth to prevent a homonym split-brain):
`LessonCouncil` (`dreaming.md`) is **ratification-oriented** — its object is
`lessons::Lesson` state (Provisional → Accepted | Rejected, in the canonical
`LessonStatus` vocabulary) inside the *self-improvement* context. This
`Council` is **design-quality-government-oriented** — its object is *spec
authoring* inside the officer-circle context. They share the lens-role
membership pattern and the word "council"; their object differs absolutely
(lessons vs specs), and neither carries the other's outcome type. Code that
manifests this `Council` carries its own outcome, never `LessonCouncil` /
`LessonStatus`.

## CouncilRemit

The four design-quality dimensions in a `Council`'s charge — architecture,
quality, efficiency, bounded-context integrity — each the standing competence
of one lens-officer. The remit is the design layer; the implementation layer
sits behind the fences named above.

## Deliberation

A `Council`'s run shape is an agentry topology, never host `TeamCreate`:
officer lens-roles converge on a commandant aggregator node, gated by a
`registry::GatePolicy` — the same N-into-1 fan-in present in
`agentry-self-host-v0`. Member output is emit-only and `FrameReview`-shaped
(`frame_review.md`, #1617): a surfaced tension is pinned and located, never a
rewrite of the spec. Integration is the commandant's
(`officer_circle.md ## Commandant`); ratification is the operator's.

## CouncilOutcome

A `Council`'s terminal is one of the existing topology verdicts: `Shipped`
(design integrated), `Failed` (irreconcilable divergence), or `ReworkNeeded`
(ratified with open items, the circle returning to `Walking` for a further
pass). A ratified-but-advisory result is a payload convention on `Shipped`,
not a new FSM terminal (RFC C-5).
