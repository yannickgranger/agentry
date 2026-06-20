# docs/roadmap/

The agentry roadmap set, in chronological order. Each file's H1 carries its
authoring date and ratification status; this index gives the ordering and
the one-line identity of each. The active roadmap is bound to dispatch
priority by `CLAUDE.md ## Active roadmap`.

## Order

1. **`current-the-agentry-way.md`** — the **active** roadmap (ratified
   2026-05-23, rebaselined 2026-05-31 post-v1.0.0). Six phases P0-P5,
   doctrine-first. P0 drained; P1 mostly landed; P2 is the next frontier.
   Retires when P0-P4 drain; P5 is ongoing and does not gate retirement.
2. **`next-self-extending-fleet.md`** — the **next** roadmap
   (product-perspective draft, 2026-05-24). Clusters N0-N8, bridges B1-B10,
   structural ceiling #968. Activates only when the current roadmap's
   P0-P4 drain.
3. **`next-next-admiral-captain-hierarchy.md`** — the **next-next** roadmap
   (preview v3, 2026-05-24). Supersedes/extends the next draft with the
   Admiral/Captain hierarchy, Strand 4, Layer 0 (B11 QoS), and the R0
   legacy-rescue cluster.
4. **`next-next-legacy-rescue-track.md`** — the R0 sub-track of the
   next-next roadmap (2026-05-25): dreaming-in-rescue-mode product track;
   first testbed qbot-core.

## Draft (not yet bound to the active pointer)

- **`role-boundary-cut.md`** — DRAFT (2026-06-07), pending operator
  ratification. The four-actor cut: Captain → spec, Coder → recon +
  implementation, daemon reconciling, every agent accountable — over the
  cfdb + graph-specs enforcement pillar, with engine isolation (RFC #1645)
  as the structural enabler. Names and sequences the through-line of the
  2026-05/06 RFC set. Does **not** flip `CLAUDE.md ## Active roadmap`;
  composes with `current-the-agentry-way.md` (subsumes parts of P4, gives
  P2/P3 a cleaner substrate). The `next-*` successors need a
  vocabulary-reconciliation pass against it before pickup.

## Companion design docs

- **`intelligence-substrate-design.md`** — DRAFT (not ratified), 10-lens
  council 2026-05-30. The **Fleet Intelligence Substrate**: a deterministic
  cross-brief *valuation layer* (smart feedback — priors, not fences).
  Folded into the roadmaps above as a cross-cluster spine
  (B6/N2/N5/N6), parked behind restoring fleet operational health. Read for
  the design rationale and the phosphene decision.
- **`twelve-factor-conformance.md`** — lens (2026-06-20). Scores agentry
  against humanlayer's *12-factor-agents*; routes each gap to an existing
  roadmap item and surfaces two **additive candidate slices** (I2
  human-contact-as-event, I4 daemon-as-stateless-reducer). Not a phase, not
  bound to the dispatch pointer; confirms `RFC-fleet-self-regression-and-durable-traces`
  as the keystone and names agentry's factors 14-16 (the doctrine layer the
  canonical list omits).

## Where the intelligence substrate sits in the chronology

It is not a standalone roadmap entry — it is a valuation spine the next
roadmap's clusters already presuppose. Placement per slot:

- **Current** — deferred / parked by its own scope gate (P3-adjacent, out
  of P0-P4, does not gate retirement).
- **Next** — its scheduled home: B6 (data set), N2 (`Lesson`), N5 (corpus +
  novelty), N6 (consumption seam). Carries one re-sequencing input —
  consumption-seam-first.
- **Next-next** — its cleanest doctrinal identity: an L1 derived index in
  the N5 authority model; feeds B11 QoS (Layer 0); the measurement facet of
  Strand 4.
