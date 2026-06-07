---
status: draft
code_landing_pr: null
council: ratified 2026-06-08 (RFC-officer-circle-and-reconciliation-loop, PR #1665; C-2 a distinct concept, C-11 cardinality operator-ratified)
rfc: docs/rfc/RFC-officer-circle-and-reconciliation-loop.md
---

# Slice Transmission

The bounded context that owns *the unit of work a coder receives*: a vertical
slice cut along the concept ladder — bounded context → concept → sub-concept →
member — and never along the file or module tree. A slice names the behavior
to realize: the concepts it touches, the invariants that bound them, the edge
of its scope. The mapping from that behavior onto the files the live tree
actually holds is the coder's, reconciled against the code; a slice that names
a file or a module has dropped to the dispatch-grain version of code altitude.

**Distinct from**: the `briefing::Brief` — the brief is the *transport*; a
slice is its *content*, not the envelope; the reconciliation loop
(`reconciliation_loop` draft) — the loop is the *trigger* that wakes a coder;
a slice is the *grain* of what each waking delivers. The two are
customer-supplier (the loop wakes, the slice is delivered), not one concept.

## SliceCarrier

A slice's carrier is the `briefing::Brief`, across two of its fields: the
slice text on `payload`, the premises and anchors on `contract`. The split is
an interface segregation — the coder's reading is `payload`, the daemon's is
`contract` — so neither consumer depends on the other's surface.

## SliceCardinality

One brief carries exactly one slice carries exactly one contract: a permanent
1:1 invariant (RFC C-11, operator-ratified 2026-06-08), with a `cfdb` fence as
its enforcement (landing in the realizing slice). The 1:1 shape is what keeps
the brief the atomic unit of FSM state, permit accounting, and convergence
feedback; an N:1 shape would bind the coder, the daemon, and the
behavior-anchor verifier to a single change on any contract-type evolution.

## LadderSeam

The concept-ladder seams that bound a slice are machine-readable only once the
dialect parses H1-as-bounded-context and heading nesting — a prerequisite in
the external `graph-specs` grammar, independent of the watcher's per-concept
delta output (RFC C-3). Until that grammar lands, a slice's boundary is
doctrine prose (`CLAUDE.md`), honored by the officer who cuts it, not a
gate-enforced cut.
