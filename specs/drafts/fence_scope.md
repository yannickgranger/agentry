---
status: draft
code_landing_pr: null
note: >
  Pre-authored draft for the #1823 gap-1 slice (the realizing brief
  instructs the coder to promote this heading into
  specs/concepts/reviewer_fence.md WITH the pub type, same PR). Origin:
  brf_work_1823a v1 rounds 1-2 — the per-fence-kind scope column on
  FENCE_MATRIX needs a new top-level pub type (the matrix is pub for
  peer-test consumption), which the coder cannot author a heading for.
---

## FenceScope

The file-scope policy column of `FENCE_MATRIX`: which changed `*.rs`
files a fence row scans. Two variants:

- `SrcOnly` — changed files outside `tests/` (the historical scope;
  complexity and callers-zero keep it — their enforcement surfaces do
  not lint test code).
- `AllChanged` — every changed `*.rs` file including `tests/` (the
  unwraps fence's scope, per
  `reviewer_fence.md INV-reviewer_fence-scope-parity`: the mechanical
  reviewer compiles `clippy --workspace --all-targets`, which lints
  test code, so a fence that skips `tests/` is a structural
  false-green — #1823).

A `FenceScope` is policy DATA on the matrix row (the
INV-reviewer_fence-matrix-driven shape: adding or changing a fence's
scope is a one-row policy edit, no logic change); the diff-enumeration
consumer applies the row's scope when selecting files for that fence's
ra-query pass. `Copy` policy enum, no behaviour of its own.
