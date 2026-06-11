# Two concurrent `just redeploy` runs double-booted the daemon; both processed the brief and their workspace-allocation fetches collided on the shared bare clone

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1829_captain_direct_bless_v1
**Class:** operator-abort

## Proof

Two `orchestratord` pids (4164102, 4164178) both started 2026-06-11
15:26:32 UTC, same sha — two captain sessions' quiescence monitors fired on
the same `orchestrator inflight` exit-0 event and both ran `just redeploy`.
Brief failure motive: `git fetch failed … cannot lock ref
'refs/heads/develop': is at bc961d22… but expected aeccf219…` — two
allocation fetches into one bare clone. The incident's intent-indexer child
died exit 125 (podman container-name collision from double-spawn). The
dashboard pidfile pointed at a dead pid (port-bind loser).

## Structural truth

`redeploy`/`dev-up`/`dev-down` assume a single operator: last-writer-wins
pidfiles, pidfile-scoped kill, no lock around the down→up critical section.
Multi-captain hosts make concurrent redeploys an unfenced race, not an
operator error.

## Fix

Killed the stray daemon, reconciled the dashboard pidfile, re-dispatched the
brief as v2 unchanged (the failure was infra; the verbs never executed).

## Prevention

#1844 — `flock` around the redeploy critical section plus a daemon-side
singleton guard on the redis liveness key.
