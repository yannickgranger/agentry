# A failed rebaser child clobbers the parent's brief-fsm-shipped success stamp on the parent's PR head — the rail has no re-stamp path, wedging a shipped, CI-green PR

**Briefs:** brf_rebaser_brf_work_1787b2_runtime_lifecycle_keys_v1_pr1851
**Class:** budget-wallclock (mislabel — the terminal reason is retry-budget
mapping of a single-attempt role failure, `cause:git_push_failed`)

## Proof

Daemon log (`~/.local/state/agentry/orchestratord.log`), one sha:

- `17:48:16 publish_fsm_status{brief=brf_work_1787b2…} sha=233f0afe85
  status=success` (parent shipped).
- `17:48:41` ci-watcher chain-triggers `brf_rebaser_…_pr1851`.
- `17:48:48` child role fails `cause:git_push_failed` (head commit
  233f0afe85 is the formatter's 17:40 commit — the child's push never
  landed); retry 1/1 → `Failed{budget_exhausted}`;
  `publish_fsm_status{brief=brf_rebaser…} sha=233f0afe85 status=failure`;
  DOL then emits a SECOND meta verdict `Failed` for the already-shipped
  parent.
- PR #1851: CI green, `mergeable: true`, merge API 405 on the lone
  required context.

## Structural truth

`publish_fsm_status` resolves rebaser briefs to the parent PR by
`pr_number`, so a child's terminal failure overwrites the parent's
success on the SAME required context — and no loop re-stamps a terminal
brief's head. A shipped, green PR wedges permanently.

## Fix

Captain restored the rail's own 17:48:16 stamp (provenance: daemon log),
merged; b2 counter-verified on develop (`01d613e1`).

## Prevention

Defect #1852 (rail-side guard: a rebaser-child failure must never
publish `failure` over a parent-shipped head; plus the DOL
double-verdict SETNX gap and the `git_push_failed` root).
