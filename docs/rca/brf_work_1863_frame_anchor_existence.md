# Watchdog declared the ci-watcher stuck on normal CI-pending polling; the rewound re-walk hit a create-only shipper that 409'd a healthy brief to terminal while the orphaned watcher merged its green PR

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1863_frame_anchor_existence_v1
**Class:** acceptance_failed (false — work converged and merged)

## Proof

- 00:07:45 shipper#1: pushed, opened PR #1897, verdict Shipped; ci-watcher spawned 00:07:49.
- 00:09:56 watchdog status `ok:false stuck:true` — "CI state remains pending for 24 iterations" (selector `all_running`). CI on this repo takes ~5–10 min; pending IS the watcher's duty cycle.
- FSM re-walked verify legs (reviewer passes, "no blockers", 00:09:43–00:10:18) and shipper#2 (00:10:27): push succeeded, then create-PR → Gitea 409 "pull request already exists [PR 1897]" → `done failed` → terminal `acceptance_failed: shipper-agentry verdict=Failed` (00:10:34).
- Orphan: original watcher still polling at 00:11:59 (post-terminal); it later saw CI green and merged PR #1897 (ca5afae4) — record says Failed, reality says merged.

## Structural truth

Three composed defects: (1) the stuck heuristic misclassifies a poll-loop role whose payloads are legitimately near-identical; (2) the stuck reaction re-walks already-shipped legs that are not idempotent — the shipper only creates, never adopts an existing PR; (3) the superseded watcher is not reaped, leaving an agent acting post-terminal.

## Fix

PR #1897 merged (the orphan completed it); slice verified on develop (`mission_frame_dispatch.rs:104`).

## Prevention

Issues #1898 (watchdog poll-role misfire + superseded-agent reaping) and #1899 (shipper adopts existing open PR for head/base instead of failing on 409). Fence: a re-ship leg must be idempotent before any rewind path may traverse it.
