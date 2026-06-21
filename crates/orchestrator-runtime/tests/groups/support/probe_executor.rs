//! Lightweight `Executor` test-double shared by the reaper sweep and the
//! daemon-resume reattach tests.
//!
//! `observe` models a per-`agent_id` running-set verdict, faithful to the prior
//! `MockInventory::container_liveness` semantics — absent agent ⇒ alive
//! (`listed: true`), configured `false` ⇒ gone (`listed: false`). The probe
//! itself always runs cleanly (`spawned`/`exit_success` true), mirroring the
//! in-memory model where there is no real `podman ps` to fail. (The reaper loop
//! calls `observe` for its container-liveness probe in
//! `reaper_ports::check_container_orphan_and_reap`.)
//!
//! `list_runs` is reached by the teardown path
//! (`ReaperSink::kill_containers` → `Executor::list_runs` + `signal`) when the
//! production `RedisReaperSink` runs against this double — both the reaper sink
//! and the per-brief / resumed `projector_task` sink hold one. It returns the
//! configured run set — empty in these in-memory tests, which spawn no runs.
//! The rest of the surface (dispatch / events / signal / await_outcome) is never
//! exercised — `signal` only fires once a run is enumerated, which these tests
//! never do — so each panics rather than return a hardcoded happy-path lie (§6
//! double faithfulness): a test that reaches those paths is mis-wired and must
//! fail loudly, not pass on a fabricated value.
//!
//! Shared `support`-cluster double (test_separation.md ### SharedTestDouble):
//! re-included by the `reaper` and `daemon_intake` aggregators via an identical
//! `#[path]`. Its `new()` is live in the reaper cluster and dead in
//! daemon_intake; the `#[allow(dead_code)]` for that lives as an OUTER attribute
//! on each consumer's `#[path] mod` line (### TestInnerAttribute), never as an
//! inner `#![allow(...)]` here.

use async_trait::async_trait;
use orchestrator_runtime::executor::{EventStream, Executor, ExecutorError};
use orchestrator_types::{
    AgentRole, BriefId, RoleSpec, RunHandle, RunOutcome, RunSignal, RunningCheck,
};
use std::collections::HashMap;

/// Per-`agent_id` running-set verdict for the reaper's `observe` probe.
/// Absent agent ⇒ alive — keeps tests that do not model containers out of the
/// container-orphan sweep, exactly as the removed `container_liveness` default
/// `Ok(Alive)` did.
pub(crate) struct ProbeExecutor {
    alive: HashMap<String, bool>,
    /// The enumerable run set the teardown path (`list_runs`) reports. Empty in
    /// the in-memory reaper tests — no runs are spawned through this double, so
    /// the truthful enumeration is empty and `signal` is never reached.
    runs: Vec<RunHandle>,
}

impl ProbeExecutor {
    /// All containers alive — the default for reaper tests that do not exercise
    /// the container-orphan path.
    pub(crate) fn all_alive() -> Self {
        Self {
            alive: HashMap::new(),
            runs: Vec::new(),
        }
    }

    /// Configure per-`agent_id` liveness; `false` ⇒ the backing container is
    /// gone (probed as `listed: false` ⇒ `ContainerLiveness::Gone`).
    pub(crate) fn new(alive: HashMap<String, bool>) -> Self {
        Self {
            alive,
            runs: Vec::new(),
        }
    }
}

#[async_trait]
impl Executor for ProbeExecutor {
    async fn observe(&self, handle: &RunHandle) -> RunningCheck {
        // Faithful to the prior `container_liveness` mock: absent ⇒ alive.
        // alive ⇒ in the running set (`listed` ⇒ `Alive`); gone ⇒ exited and
        // not listed (`Gone`). The probe itself runs cleanly — there is no real
        // `podman ps` to fail, so `spawned`/`exit_success` are always true and
        // the `Uncertain` corner is covered by the pure `from_ps_probe` table.
        let alive = self.alive.get(&handle.agent_id).copied().unwrap_or(true);
        RunningCheck {
            spawned: true,
            exit_success: true,
            listed: alive,
        }
    }

    async fn dispatch(
        &self,
        _spec: RoleSpec,
        _role: &AgentRole,
    ) -> Result<RunHandle, ExecutorError> {
        unimplemented!("ProbeExecutor models `observe` + `list_runs` for the reaper sweep")
    }

    fn events(&self, _handle: &RunHandle) -> EventStream {
        unimplemented!("ProbeExecutor models `observe` + `list_runs` for the reaper sweep")
    }

    async fn signal(&self, _handle: &RunHandle, _sig: RunSignal) -> Result<(), ExecutorError> {
        unimplemented!("ProbeExecutor models `observe` + `list_runs` for the reaper sweep")
    }

    async fn await_outcome(&self, _handle: &RunHandle) -> Result<RunOutcome, ExecutorError> {
        unimplemented!("ProbeExecutor models `observe` + `list_runs` for the reaper sweep")
    }

    async fn list_runs(&self, scope: Option<&BriefId>) -> Vec<RunHandle> {
        // Faithful: report the configured run set, filtered to `scope` when a
        // brief is named. Empty in these tests (none spawn runs), so the
        // reaper's teardown enumerates nothing and `signal` is not reached.
        self.runs
            .iter()
            .filter(|h| scope.is_none_or(|b| &h.brief_id == b))
            .cloned()
            .collect()
    }
}
