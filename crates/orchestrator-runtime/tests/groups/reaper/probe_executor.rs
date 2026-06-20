//! Lightweight `Executor` test-double for the reaper container-orphan sweep.
//!
//! The reaper loop's only `Executor` call is `observe` — the container-liveness
//! probe in `reaper_ports::check_container_orphan_and_reap`. This double models
//! exactly that: a per-`agent_id` running-set verdict, faithful to the prior
//! `MockInventory::container_liveness` semantics — absent agent ⇒ alive
//! (`listed: true`), configured `false` ⇒ gone (`listed: false`). The probe
//! itself always runs cleanly (`spawned`/`exit_success` true), mirroring the
//! in-memory model where there is no real `podman ps` to fail.
//!
//! The rest of the `Executor` surface (dispatch / events / signal /
//! await_outcome / list_runs) is never exercised by the reaper sweep, so each
//! panics rather than return a hardcoded happy-path lie (§6 double
//! faithfulness): a reaper test that reaches those paths is mis-wired and must
//! fail loudly, not pass on a fabricated value.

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
}

impl ProbeExecutor {
    /// All containers alive — the default for reaper tests that do not exercise
    /// the container-orphan path.
    pub(crate) fn all_alive() -> Self {
        Self {
            alive: HashMap::new(),
        }
    }

    /// Configure per-`agent_id` liveness; `false` ⇒ the backing container is
    /// gone (probed as `listed: false` ⇒ `ContainerLiveness::Gone`).
    pub(crate) fn new(alive: HashMap<String, bool>) -> Self {
        Self { alive }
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
        unimplemented!("ProbeExecutor models only `observe` for the reaper sweep")
    }

    fn events(&self, _handle: &RunHandle) -> EventStream {
        unimplemented!("ProbeExecutor models only `observe` for the reaper sweep")
    }

    async fn signal(&self, _handle: &RunHandle, _sig: RunSignal) -> Result<(), ExecutorError> {
        unimplemented!("ProbeExecutor models only `observe` for the reaper sweep")
    }

    async fn await_outcome(&self, _handle: &RunHandle) -> Result<RunOutcome, ExecutorError> {
        unimplemented!("ProbeExecutor models only `observe` for the reaper sweep")
    }

    async fn list_runs(&self, _scope: Option<&BriefId>) -> Vec<RunHandle> {
        unimplemented!("ProbeExecutor models only `observe` for the reaper sweep")
    }
}
