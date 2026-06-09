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

`dispatch` has **zero headroom**. Even one linear `let … = helper().await?;`
(the `?` + the returned-role rebinding) costs the +1 that overflows. No brief
framing reduces a *pre-existing* function's complexity — the function must
shrink first. Two strikes on the identical blocker → RC-B verb-tweak path closed.

## Fix

Captain-direct: decompose `dispatch` (extract the per-pass loop body + recon
gate into helpers) to ~10, restoring headroom; then the sidecar integration
fits. Hand-coded — the fleet cannot refactor pre-existing `dispatch` inside a
feature brief.

## Prevention

Pre-dispatch complexity-headroom gate: a brief adding to a function within 2 of
the ceiling MUST decompose first (`scripts/complexity_headroom.py` + CLAUDE.md
## Brief discipline).
