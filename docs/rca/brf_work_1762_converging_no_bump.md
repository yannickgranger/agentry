# The permit fence SIGKILLs the session on a /tmp scratch-file Write, and the verdict hides it as claude_failed with empty detail — so every round re-learns the fatal pattern

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1762_converging_no_bump_v1, _v2, _v3 (three strikes — hard stop)
**Class:** permit-scope kill, unfaithful verdict
**Note:** _v4 died of a DIFFERENT root cause (ci-watcher rework verdict
black-holed to `CiState::Pending` → fsm_settled barrier timeout) — see
`brf_work_1762_converging_no_bump_v4.md`.

## Proof

All three rounds died ON a `Write` to `/tmp` (`check_walking.py`,
`fix_walking.py`, `check_walking.py` — transcript-final tool calls). The
signed permit scope is `fs:write:/workspace/** + /recon/**`;
`enforce_scope` (claude.rs) kills the child on the first out-of-scope
write-tool line. Kill → empty stderr → `cause:claude_failed`, `detail:""`,
`exit 0` shape. Rate limits were healthy in v3 (`allowed/allowed`,
dedicated plan) — the earlier window-exhaustion theory was wrong for this
lineage. v3's fatal write came from a Task subagent.

## Structural truth

Three compounding defects: (1) the kill reason is known at kill time
(`emit_tool_refused` fires) but the verdict drops it — unfaithful, the
1761a family; (2) a whole-session SIGKILL for one scratch write burns a
40-min round disproportionately; (3) `/tmp` scratch scripts are a trained
model habit no prompt teaching counters — and the prior-round digest
faithfully re-taught the pattern each round because the kill reason was
invisible.

## Fix

No v4 until: brief/prompt teaches scratch files belong under `/workspace`,
AND the verdict carries the refusal (see filed issue).

## Prevention

Filed: faithful scope-kill verdict + refuse-don't-kill consideration +
coder-prompt scratch-location teaching. The plan-isolation swap (13:30Z)
stands on the independent 1741b1 contention evidence.
