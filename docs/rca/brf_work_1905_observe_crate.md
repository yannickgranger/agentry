# Two stacked environment defects killed a twice-reviewed brief: the rustfmt canon split (1865b strike 2) burned both attempts, then the shipper's non-idempotent PR-create turned the captain-accept resume into terminal Failed

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause. -->

**Briefs:** brf_work_1905_observe_crate_v1
**Class:** retry-exhausted (true record: environment + shipper defect, not the diff)

## Proof

- Attempt 1: coder/formatter/verifiers/reviewers all green; PR #1909; CI red in
  40s on the formatter's `__`-first import re-sort — rustfmt 1.9 (rust:1.96
  container) vs CI's cached 1.93/rustfmt 1.8 (`docs/rca/
  brf_work_1865b_lock_poison_paths.md`, strike 2 — the `style_edition = "2021"`
  pin does NOT govern 1.9's import sort; reproduced in-container).
- Attempt 2: rework coder correctly produced zero changes (non-actionable CI
  finding) and parked; captain accepted; reviewers green AGAIN; shipper died in
  6s: PR-create returned 409 `pull request already exists` (#1909 still open),
  `parse_pr_response` → None → `emit_done(Failed)` → terminal
  `Failed{retry_exhausted}`, workspace reaped.

## Structural truth

Two independent fences missing: (1) CI toolchain parity (cache accident), and
(2) the shipper treats an existing open PR for the same head/base as fatal —
every re-ship path (rework-after-ship, captain-accept resume) hits it.

## Fix

CI rustup cache moved aside + version-keyed seeding (PR #1910). v2 re-dispatch
on a fresh branch; #1909 closed superseded.

## Prevention

PR #1910 (toolchain parity fence). Shipper 409-idempotence defect filed for the
fleet: on 409, resolve the existing open PR for head/base and proceed shipped.
