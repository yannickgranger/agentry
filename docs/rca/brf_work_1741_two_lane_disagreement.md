# Captain sized a two-crate cascading-type slice as one brief — the coder session drowned in the read surface and the reaper fired before the first commit

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1741_two_lane_disagreement_v1
**Class:** wall_clock_budget / brief-too-big

## Proof

Trace: workspace ready 04:55:48Z, exactly one `calling claude -p`, then no
runner event until the reaper's `wall-clock budget exceeded` at 05:25:43Z
(1800s). No commit, no self-review, no `auto/` branch pushed — the session
never finished discovery plus the first edit pass.

## Structural truth

The slice spans the lane enum + spec promotion, the wire field with
back-compat, lane stamping at every construction site, the emission-side
invariant, the self-review prompt teaching, AND the reviewer adjudication
check — ~2,500+ LOC read surface across two crates with cascading type
changes. That is the documented split profile: the producer and the
consumer of a new wire shape do not fit one session.

## Fix

Split a-then-b on the producer/consumer seam: **1741a** = enum + heading
promotion + field + emission invariant + prompt (wire producer);
**1741b** = records-to-reviewer + spec_ref adjudication Blocker (consumer),
dispatched only after 1741a merges.

## Prevention

The sizing table alone missed this; the split test is the prevention:
does the slice both PRODUCE and CONSUME a new wire shape across crates?
If yes — split first, never budget up.
