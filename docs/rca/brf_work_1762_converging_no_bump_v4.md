# A ci-watcher ReworkNeeded verdict translates to CiState::Pending (an FSM no-op) while the driver's settle barrier demands a retry bump — every red-CI brief stalls 10 minutes and dies as an opaque fsm_settled timeout

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     v4 ONLY — v1-v3 died of a different cause (permit-fence SIGKILL,
     see brf_work_1762_converging_no_bump.md). -->

**Brief:** brf_work_1762_converging_no_bump_v4 (also brf_work_1630_callers_gate_v2)
**Class:** verdict-translation split-brain, unfaithful terminal detail

## Proof

Terminal: `acceptance_failed — fsm_settled barrier timeout after ~10min
(started_attempt=1 had_rework=true expect_shipped=0)`. Gitea CI reported red
with no enumerable context; ci-watcher emitted the finding + `done
rework_needed` (ci_watcher_runner.rs `emit_ci_red`). The driver counted it as
rework (`had_rework=true`, brief_execution_driver.rs:998) and the barrier
waits for `retry.attempt > started_attempt` (`fsm_settled`, :525). But
`translate_ci_watcher_done` (lifecycle_ports.rs:393) maps `ReworkNeeded` →
`CiState::Pending`, and `Walking + CiResult(Pending)` is `state.clone()`
(lifecycle.rs:694) — no bump, ever. 10-min stall, brief failed, work merged
manually (PR #1780).

## Structural truth

The runner's contract ("CI red → rework_needed for coder loop-back") and the
FSM translation ("ReworkNeeded → Pending, stay") are split-brained;
`brief_lifecycle.md`'s mapping table codified the broken side ("the next poll
tick can advance it" — no such tick exists). The advertised red-CI → coder
loop-back path has never worked under FSM authority. The real cause (gitea
red, no context) is invisible in the verdict — the 1761a unfaithful-verdict
family.

## Fix

Cause-routed translation: code-red `ReworkNeeded` → `CiResult(Failed)`
(budget-consuming rework per INV-InfraBlockerNoBump); `ci_runner_pending` /
`ci_runner_unreachable` → stay + watcher respawn; `infra_ci` → faithful
terminal. Requires `compute_verdict` to stop dropping `cause:` on
ReworkNeeded verdicts (spawner.rs:1593).

## Prevention

The translation table in `brief_lifecycle.md` reconciles to the runner
contract in the same PR; translation-layer tests pin every ci-watcher
verdict×cause pair to its FSM event so a new verdict cause cannot silently
become a Pending no-op again.
