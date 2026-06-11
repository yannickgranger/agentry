# The Captain dispatched a behaviour-neutral brief onto a file carrying a pre-existing zero-tolerance fence violation — the unfixable-in-scope blocker looped the pipeline until the wall clock died

**Briefs:** brf_work_1787c_runtime_dispatch_cli_keys_v1
**Class:** budget-wallclock

## Proof

State log (33 records): pipeline ran clean through formatter +
ac-verifiers; `reviewer-mechanical` flagged
`dream_listener.rs:327 expect call` (origin: ra-query `unwraps` fence,
severity blocker) — a PRE-EXISTING `.expect()` in a touched file. The
coder correctly produced an empty rework twice (fixing it would violate
the brief's behaviour-neutral contract) → parked
`AwaitingCaptainDecision` → Captain accepted → full chain re-ran,
mechanical shipped 18:44:48 — wall budget (2700s from 18:02:31) died
18:49:33 during the final reviewer. Retry counter read `attempt 4,
max 2` post-accept.

## Structural truth

A touched file with a pre-existing fence violation makes a
behaviour-neutral brief unconvergeable: the blocker is real to the
fence, unfixable inside the scope fence, and every loop (rework,
park, post-accept re-run) bills the same wall budget. Park time also
bills the wall clock despite `INV-CaptainRework` budget-neutrality
(defect filed).

## Fix

Fix-first sequencing: retire the panic paths (#1856 —
`dream_listener.rs:327`, `intake_validation.rs:628`) in their own
behaviour-bearing brief, then re-dispatch the migration.

## Prevention

Pre-dispatch fence-scan: every verb-target file is scanned for
`unwraps`-fence violations before dispatch (the checklist's
"never dispatch onto an at-gate function" rule, generalised to
reviewer fences).
