# The reviewer-mechanical acceptance finding is a raw 2000-byte stdout/stderr tail, not the specific failing check — so on a quality-mech (structured-JSON) failure the coder gets a noise wall, never the actionable clippy error, and cannot patch the named site

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Brief:** brf_work_1530_forge_port_extraction_v2 — `acceptance_failed`, reviewer-mechanical rework budget exhausted (2/2) on the identical blocker every round
**Class:** code-quality (clippy `unwrap_used`, rework non-convergence)

## Proof

reviewer-mechanical acceptance: `fmt` ok, `test` ok, **`clippy` ok=false** — `used unwrap() on an Option value` at `crates/orchestrator-runtime/tests/groups/daemon_intake/forge_port_substitution.rs:99` (`assert_eq!(result.unwrap(), expected)`), `-D clippy::unwrap-used`. Identical file:line on every attempt. `Cargo.toml [workspace.lints.clippy] unwrap_used = "warn"` + quality-mech `--all-targets -D warnings` ⇒ fatal on `tests/`. `expect_used` intentionally allowed.

## Structural truth

NOT a tooling failure — the sidecar served and the coder drove the cascade with `ra_query_callers` (mission core proven). `build_rework_banner` ALREADY says "patch the named sites, don't regenerate." The defect is upstream: `reviewer_mechanical_runner` builds the Blocker finding as `tail -50 stderr` + `---stdout---` + `tail -20 stdout`, truncated to 2000 bytes. The acceptance command is `quality-mech`, which prints a **structured JSON report** of per-check results — so that raw tail is a JSON wall, and the one actionable check (`clippy ok=false`, `forge_port_substitution.rs:99`, `unwrap_used`, "use `expect()`") is buried among passing checks and test stdout. The coder cannot surface the named site from noise, so the blocker repeats until the rework budget (2) exhausts.

## Fix

`reviewer_mechanical_runner`: when the acceptance output parses as a quality-mech report, emit **one clean Blocker finding per FAILING check** (check name + that check's `stderr`), not the raw byte-tail. Coder-runtime change. Do NOT pre-load an unwrap rule into the coder — the lint stays the reviewer's fence (`reviewer_fence.md`).

## Prevention

The finding the coder reworks against must be the **actionable failing check**, machine-extracted from the structured acceptance report — never a byte-tail of the raw stream. This fixes the whole code-quality class (any quality-mech failure: clippy, fmt, test), not just `unwrap_used`.
