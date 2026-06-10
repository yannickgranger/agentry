# Captain re-dispatched the producer split with the consumer's Blocker test still in the ACs — the brief contradicted its own scope split and was aborted pre-park

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1741a_two_lane_producer_v1
**Class:** captain / brief-contradiction (surgical abort, not an organic death)

## Proof

The submitted body (Redis `:body`) carried, simultaneously: an AC
demanding the behavior test "a lane-1 record whose citation the
reviewer judges non-adjudicating produces a Blocker" (reviewer-tier),
and the AC "the reviewing tier is untouched in this diff" plus a SCOPE
SPLIT clause forbidding any touch of the reviewing tier. Ledger entry
05:32:29Z "killed by signal 9 (exit 137)" is the operator-side
`orchestrator abort` two minutes into the session — not a runner death.

## Structural truth

The #1756 RCA split (producer/consumer) was applied to the title and
scope prose but not swept through the test list and ACs. Same class as
the B3b1 v2/v3 parks: re-dispatch with a known stale clause. A coder
cannot lane-1 out of it — 1741a IS the lane-1 implementation.

## Fix

v2 dispatched 05:33Z: Blocker test moved to 1741b where the split puts
it; constraint (b) rescoped to wire-shape compatibility
(emission-side validation = presence/shape only).

## Prevention

Split-derived re-briefs get a contradiction sweep before submit: every
AC or test mention of the severed half moves with it. Mechanical
candidate: reject a brief whose AC text references a tier its scope
declares untouched.
