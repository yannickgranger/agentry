# The wall-clock ceiling prices work, but the pipeline pays in throughput — verifier floor and session contention are unmodeled

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1741b1_lane1_reviewer_transport_v1, _v2
**Class:** budget-wallclock (×2)

## Proof

v1 (1500s): coder shipped at 1108s with a complete, acceptance-passing diff
(survives at `auto/…_v1` @ `820e74f5`); reviewer-claude SIGKILLed mid-review
at 1924s. v2 (1800s, carrying a prior-round digest): coder needed only
35 tool calls vs v1's 88 (−60%, the digest's work-axis effect) yet took
2210s — 63s/action vs v1's 12.6s/action, a ~5× throughput collapse under a
parallel captain session sharing the Claude Max five-hour window
(`overageStatus: rejected, out_of_credits` in the stream); killed at 2443s.

## Structural truth

`budget.max_wall_seconds` bounds the whole role pipeline. Two costs are not
in the sizing table: the verifier tier's near-fixed ~800s floor, and token
throughput, which is shared mutable state across concurrent sessions — the
same work costs 1× or 5× wall-clock depending on contention.

## Fix

Hold v3 until the five-hour window resets (~12:40Z) / contention clears;
re-dispatch unchanged at 1800s — at nominal throughput the digest-reduced
work fits with margin.

## Prevention

Budget evaluation adds the verifier floor to the coder estimate. Structural:
#1766 presets must encode the floor; filed follow-up — the daemon's budget
reaper should account a throughput signal (e.g. rate-limit events on the
stream) rather than pricing wall-clock as if throughput were constant.
