# A duplicate concurrent FSM walk started from scratch mid-flight and its create-only shipper 409'd a healthy brief to terminal while the live rail's orphaned watcher merged its green PR

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline.
     CORRECTED 2026-06-12: the original H1 blamed a watchdog-stuck rewind;
     state_log archaeology falsified that — see §Proof. -->

**Briefs:** brf_work_1863_frame_anchor_existence_v1
**Class:** acceptance_failed (false — work converged and merged)

## Proof

`state_log`: at 00:07:35, while the live walk advanced to shipper
(attempt=2, full evidence), a second walk record appears —
`walking coder-claude-agentry attempt=1 evidence={}` — a fresh execution
interleaving the same state keys. Walk#2 re-ran the pipeline
(00:08:05–00:10:12), its shipper 409'd on PR #1897 at 00:10:34 → terminal
`acceptance_failed`. The first watchdog `stuck:true` verdict is 00:09:56 —
**2m21s after** walk#2 began; no code path consumes a stuck Status into a
rewind (only `maybe_escalate_kill`, which never fired). The live rail's
ci-watcher polled 54 healthy iterations and merged PR #1897 at 00:12:25 —
post-terminal, record contradicting reality.

## Structural truth

Three composed defects: (1) nothing enforces one-walker-per-brief — a
duplicate driver can start from the graph root mid-flight (#1920, trigger
unattributable: daemon log truncated on restart); (2) the ship leg is
create-only, so any second traversal 409s (#1899); (3) terminal verdict
does not reap the brief's live agents (#1898 rescoped).

## Fix

PR #1897 merged (the orphan completed it); slice verified on develop.

## Prevention

#1920 (atomic single-walker guard + log retention), #1899 (shipper adopts
existing open PR), #1898 (poll-loop stuck semantics + post-terminal reap).
Fence: a re-ship leg must be idempotent before any re-walk path may
traverse it.
