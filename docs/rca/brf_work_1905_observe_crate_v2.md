# The #1823 gap-1 fix overshot: the unwraps fence blocks `expect` — a class clippy never lints — so any diff touching an existing test file collects false-red Blockers and grinds to retry exhaustion

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause. -->

**Briefs:** brf_work_1905_observe_crate_v2
**Class:** retry-exhausted (false-red: fence/clippy class disparity, not the diff)

## Proof

- reviewer-claude's fence emitted **66 Blocker `expect call` findings**, all in
  the five `orchestrator-runtime/tests/groups/` files whose only diff change
  was the import-path swap to `orchestrator-observe` — every flagged site is
  pre-existing, idiomatic test `.expect()`.
- reviewer-mechanical (the actual `clippy --workspace --all-targets -- -D
  warnings`) **shipped the same diff, twice**. Fence red + clippy green =
  false-red.
- Cargo.toml `[workspace.lints.clippy]`: `unwrap_used = "warn"`;
  "`expect_used` intentionally omitted — `.expect(\"context\")` is idiomatic
  in tests". The fence enforced a rule the tree's lint policy rejects.
- Both rework rounds returned the identical finding set → structural, not
  coder-fixable (rewriting 66 sanctioned expects is not in a MOVE's scope).

## Structural truth

INV-reviewer_fence-scope-parity was implemented on the file axis
(`AllChanged`, correct) but violated on the class axis: ra-query enumerates
unwrap AND expect; the threshold `SeverityAtLeast(Low)` swallows both. Parity
must hold in both directions — the fence may not skip a surface clippy lints,
and may not block a class clippy never lints.

## Fix

`unwraps_to_findings` skips `method == "expect"` sites (this PR), with the
class-parity sentence added to the spec invariant.

## Prevention

The spec's class-parity clause + the `unwraps_emits_one_per_unwrap_site_and_skips_expect`
test pin. Fleet wedge cleared; v3 of the observe extraction re-dispatches on it.
