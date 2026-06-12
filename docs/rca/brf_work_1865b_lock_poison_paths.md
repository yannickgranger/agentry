# The pipeline and CI enforce contradictory rustfmt canons — verifier containers float to the image toolchain's rustfmt while CI runs an older cached one, so a fmt-clean pipeline ships a CI-red PR

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1865b_lock_poison_paths_v1
**Class:** retry-exhausted (true record; root cause is gate-parity, not the diff)

## Proof

- Attempt 3 (`f2637640`): formatter found nothing to fix; reviewer-mechanical
  quality-mech (fmt --check is check #1) green; shipper opened PR #1901; CI
  `fmt + clippy + test` red in 40s; ci-watcher ReworkNeeded with zero retry
  budget left → terminal 00:32:05Z.
- Sole CI blocker: import order `{__workspace_root_for_test, BriefWorkspace}`.
- rustfmt 1.9.0 (rust:1.96 container + `rustup component add rustfmt`)
  REQUIRES underscore-first — the coder's order was canonical in-pipeline.
- rustfmt 1.8.0 (CI's cached `RUSTUP_HOME=/cache/rustup` toolchain; host
  1.93 agrees) requires the opposite. Same SHA, two canons.

## Structural truth

No repo-level rustfmt pin (edition 2021, no rustfmt.toml). rustfmt changed
default import version-sorting between generations; the verifier tier floats
with the image while CI is pinned by a cache accident. Every gate behaved
correctly per its own rustfmt.

## Fix

Captain recovery commit `de72dc0f` (1.8-canonical fmt) on the PR branch;
merged on green.

## Prevention

`rustfmt.toml` with `style_edition = "2021"` (lands with this RCA) — both
rustfmt generations then emit the current tree's canon; a future CI cache
refresh cannot flip the repo-wide format.
