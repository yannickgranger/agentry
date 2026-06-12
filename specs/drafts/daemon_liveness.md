---
status: draft
code_landing_pr: null
promote_into: specs/concepts/orchestration.md (beside ## BriefSequencer)
issue: 1968
note: >
  Pre-authored type headings for the intake-loop liveness record
  (orchestration.md ## BriefSequencer, "Liveness surface"). The
  realizing slice promotes both headings into orchestration.md in the
  same PR that lands the pub types, per the spec pre-existence
  mechanics (a new top-level pub type and its ## heading are
  hard-coupled). Prose contract already landed in orchestration.md;
  this draft carries only the gated type headings.
---

# Daemon liveness

The intake loop's observable pulse. Written by the `BriefSequencer`
(`orchestration.md ## BriefSequencer`, "Liveness surface (#1968)") to
`agentry:daemon:liveness` in state redis so an operator or watcher can
distinguish a legitimately silent daemon (idle, held, permit-waiting)
from a wedged one without killing the process.

Distinct from `monitoring.md`'s agent heartbeat (`## AgentRow`,
"update on heartbeat") — that tracks per-AGENT liveness inside a
brief's execution; this record tracks the DAEMON PROCESS's intake
loop itself, which is silent precisely when no agent is running.
Distinct from `build_provenance.md`'s boot marker — that records
WHICH build is serving (written once at boot); this record proves the
loop is still TURNING (refreshed continuously).

## DaemonLiveness

The liveness record serialized to `agentry:daemon:liveness`: the
loop's current `LivenessState`, the intake cursor position, and the
write timestamp. Best-effort — a failed write is logged and never
blocks intake. Refreshed on every idle-read iteration, on every
hold-loop tick, and on every permit-wait tick; consumers treat a
stale timestamp (beyond a small multiple of the refresh cadence) as
the wedged signal.

## LivenessState

Rich enum naming the loop state the record was written from: idle
(blocking stream read, nothing newer than the cursor), hold
(pending-redeploy admission hold active), awaiting-permit (inline
per-project semaphore wait), dispatching (a brief is being admitted /
driven). Never a bare bool or string — the state names are the
operator's diagnosis vocabulary.
