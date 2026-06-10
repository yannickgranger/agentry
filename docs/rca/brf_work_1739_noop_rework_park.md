# v1 died of the nil-rework class it was fixing (recursive instance of the gatherer-v2 root cause), seeded by a captain step-9 miss on an at-ceiling host function

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1739_noop_rework_park_v1
**Class:** harness / rework-loop (same class as
`docs/rca/brf_work_1728_mission_gatherer.md` § v2)

## Proof

Attempt 1: real fence blocker — `ra-query` cognitive complexity 15 on the
short-circuit's host function (`fn run`): the +1 branch hit the wall.
Rework requested 00:05:43; the rework session ran 66 s, emitted ZERO
changes; the unguarded short-circuit shipped the nil at 00:06:53; the
unchanged tree re-hit the identical blocker; reviewer budget 2/2 → terminal.

## Structural truth

Two stacked causes. (a) Captain: pre-dispatch checklist step 9 skipped —
the host function's complexity was never measured before dispatching a
branching change onto it. (b) Harness: the nil-rework defect — the exact
defect this brief fixes — consumed the rework that would have extracted
the helper. Nil-rework strike 2 of 2 observed that day.

## Fix

v2 (`brf_work_1739_noop_rework_park_v2`, shipped first-attempt,
merge f3dca6c7): the complexity boundary grounded verbatim from v1's
blocker — the decision lands in a focused unit, the host gains no branch —
so the broken rework lane was never engaged.

## Prevention

The shipped fix IS the class prevention (no-op rework parks). Captain-side:
FRAME-REVIEW prompts now always include a complexity check on every
function a verb adds branching to (step 9 compliance made mechanical, not
recalled).

## Re-attribution (2026-06-10, #1746)

v1's nil rework round shares the structural cause filed as #1746: rework
findings are addressed to the resolved upstream (`formatter-agentry`),
never to the coder the FSM rewinds to, so the rework coder boots with an
empty findings inbox. v1's coder did not ignore the complexity-15 blocker
— it never received it. See `docs/rca/brf_work_1728_mission_gatherer.md
## Re-attribution` for the mechanism and the two-layer fix.
