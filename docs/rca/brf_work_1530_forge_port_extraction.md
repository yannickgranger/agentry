# Rework regenerates the flagged artifact instead of patching the reviewer's specific finding, so the coder reproduces idiomatic `.unwrap()` and the identical `unwrap_used` blocker survives every attempt

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Brief:** brf_work_1530_forge_port_extraction_v2 — `acceptance_failed`, reviewer-mechanical rework budget exhausted (2/2) on the identical blocker every round
**Class:** code-quality (clippy `unwrap_used`, rework non-convergence)

## Proof

reviewer-mechanical acceptance: `fmt` ok, `test` ok, **`clippy` ok=false** — `used unwrap() on an Option value` at `crates/orchestrator-runtime/tests/groups/daemon_intake/forge_port_substitution.rs:99` (`assert_eq!(result.unwrap(), expected)`), `-D clippy::unwrap-used`. Identical file:line on every attempt. `Cargo.toml [workspace.lints.clippy] unwrap_used = "warn"` + quality-mech `--all-targets -D warnings` ⇒ fatal on `tests/`. `expect_used` intentionally allowed.

## Structural truth

NOT a tooling failure — the ra-query sidecar spawned, served, and the coder drove the cascade with `ra_query_callers` (mission core proven). The blocker is one line. On rework the coder receives the full brief + a generic banner and **regenerates** the test — reproducing the idiomatic `.unwrap()` its training bias favours — instead of applying clippy's own "consider using `expect()`" hint. agentry deliberately requires `.expect("context")` even in tests, so the house lint and the bias collide every attempt.

## Fix

Make rework **surgical** (Prevention). Do NOT pre-load an unwrap rule into the coder — that is the reviewer's fence (`reviewer_fence.md`), not a coder standing order.

## Prevention

When reviewer-mechanical rejects on a clippy finding carrying a machine fix-hint, the rework prompt must surface that specific finding+hint as a **patch** instruction pinned to the file:line — not hand back the whole intent to regenerate. A regenerating coder reproduces exactly the house-lint-rejected idioms.
