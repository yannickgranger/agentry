# Post-f1e66c9b deploy, duplicate/phantom RoleStarted events reach the FSM in Walking and terminal-fail every captain-mission and sleeptime brief

## Proof
Last idx ship on ea2d1d1f binaries 19:49:38Z; deploy 19:51:03Z; four daemon_error
FSM rejections 19:51:23–19:52:11Z (briefs 74b1, idx_74b1, idx_7cc3 ×2); rollback
to ea2d1d1f 20:01Z; health tick 20:02Z → idx ships again. Issue #1866 carries the
full timeline.

## Structural truth
The FSM accepts RoleStarted only from Submitted; the event source yields any
BriefEvent-shaped stream payload straight through (lifecycle_ports.rs ~261).
One routed CaptainTick produced TWO same-millisecond brief mints (74b1 + 7cc3,
7cc3 unlogged) and a RoleStarted from an agent id never spawned (agt_…3cec).
Window: #1856 + #1859 merges. Mechanism unpinned — interaction defect, not a
single diff.

## Fix
Open — owned by #1866. Fleet held on ea2d1d1f until fixed; develop NOT reverted.

## Prevention
Candidate fences (decide in the fix PR): FSM treats duplicate RoleStarted in
Walking{same node, empty evidence} as idempotent no-op instead of DaemonError;
event-source rejects BriefEvent-shaped payloads from non-daemon writers
(provenance tag on daemon-side lifecycle pushes).
