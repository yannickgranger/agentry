# Captain authored a truncated spec-anchor section — `body_has_heading` is exact-match and the heading carries a parenthetical suffix

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1917_composer_qname_grounding_v1, brf_work_1917_composer_qname_grounding_v3
**Class:** captain-authoring (anchor section truncated)

## Proof

Intake trace: `intake-reject: anchor unresolved — A1=spec file at
.../specs/concepts/mission.md has no heading matching "#### Operational
invariants"`. The real heading on develop @ `01e38ef8` is
`specs/concepts/mission.md:57` → `#### Operational invariants (not enforced
by graph-specs)`. `anchor_resolver.rs::body_has_heading` compares the full
heading text case-insensitively after stripping `#`s — a prefix is not a
match, by design.

## Structural truth

A spec_concept anchor's `section` must carry the heading **verbatim,
including suffixes**. Nothing pre-submit resolves spec anchors: `captain
dispatch --dry-run` validates schema only, so the mismatch surfaces only at
intake. v3 (sibling session) was a blind re-stamp of the same anchor —
second strike on an undiagnosed blocker.

## Fix

v2 dispatched with the verbatim section; passed intake 2026-06-12 17:34.

## Prevention

Pre-submit anchor resolution in `captain dispatch` — run the same
`resolve_spec_concept_anchor` path against the local tree and fail the
dry-run on unresolved anchors (#1966).
