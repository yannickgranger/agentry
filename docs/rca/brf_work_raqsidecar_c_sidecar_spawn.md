# `dispatch` is at the cognitive-complexity ceiling (14 of 15), so any added statement overflows the fence

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_raqsidecar_c_sidecar_spawn_v1, brf_work_raqsidecar_c_sidecar_spawn_v2
**Class:** complexity-fence

## Proof

`ra-query complexity crates/orchestrator-runtime/src/executor/localpodman.rs` →
`dispatch` cognitive **14** on develop (no sidecar). v1 inlined the
detect/spawn/clone/inject branch → reviewer-claude Blocker `complexity 18`. v2
extracted the integration to a helper (the v1 RC fix) → still Blocker
`complexity 15`. Ceiling is 15, rule is `< 15`.

## Structural truth

`dispatch` already sat **at** the gate (14, wall is `< 15`). A function at the
gate is pre-existing debt, not a function with "headroom" to spend — even one
linear `let … = helper().await?;` overflows it, and no brief framing shrinks a
*pre-existing* function. The feature was dispatched onto a target that already
violated the standard. Two strikes on the identical blocker → verb-tweak path
closed.

## Fix

Captain-direct decomposition of `dispatch` (extract per-pass body + recon gate
into helpers) to 7; the sidecar wiring then fits cleanly.

## Prevention

Two layers, no script: (1) the coder writes the simplest impl under the hard
wall — `docs/coding-standards.md`, injected into the coder prompt, enforced by
`reviewer_fence.md`; (2) the Captain never dispatches a feature onto a function
*already* at the gate — split it behaviour-neutral first (CLAUDE.md ## Brief
discipline). The earlier "complexity-headroom" script encoded a budget model
(spend complexity up to a ceiling) and was deleted — the gate is a wall.
