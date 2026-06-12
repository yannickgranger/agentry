# Rebaser child dies after the parent's Shipped verdict — the green PR has no surviving actor to merge it (#1799, second variant)

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_rebaser_brf_work_1918b2_spawner_watchdog_args_v1_pr1930
**Class:** rebaser-noop

## Proof

PR #1930 (brief `brf_work_1918b2`, shipped 09:31Z): CI green,
`brief-fsm-shipped: success`, `mergeable: true` — open with zero roles left.
Daemon log 09:31:08Z: `pr-rebaser-agentry verdict=Failed
reason=cause:git_push_failed`; then `DOL: compose refused — verdict_emitted
flag already set`. Ledger class `rebaser-noop`, 6 records; same-day sibling
`..._1918b4_..._pr1929` failed identically yet its PR merged (ci-watcher's
merge raced ahead of the rebaser), proving the strand is timing-dependent,
not deterministic.

## Structural truth

The chain-trigger design verdicts the parent Shipped **before** the rebaser
child completes, and nothing re-watches the PR after the child terminates.
Child failure modes differ (#1799 v1: budget_exhausted wedging a required
context; here: git_push_failed leaving a mergeable PR unmerged) but the truth
is one: **post-verdict PR responsibility is owned by no role**.

## Fix

Captain merged #1930 by hand (CI green, fleet-validated — completing the
recorded Shipped intent). Evidence added to #1799.

## Prevention

Structural home is #1799: the rebaser chain must re-arm a watcher (or defer
the parent verdict) so a terminal child can never orphan an open PR. Until it
lands: post-ship self-audit checks every shipped brief's PR actually merged.
