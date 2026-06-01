//! LocalPodman adapter for the Executor port (RFC #722).
//!
//! Implements [`crate::executor::Executor`] for the rootless-Podman substrate.
//! It currently WRAPS [`crate::spawner::PodmanSpawner::run_agent`] for
//! spawn/run and delegates the abort kill to
//! [`orchestrator_infra::runtime_registry::kill`], so the adapter contains no
//! podman literal of its own and passes the `arch-ban-podman-outside-spawner`
//! fence unchanged. `run_agent` is implemented inline at lines 95 and 119; the podman-fence exemption for executor/ is in place.

use crate::spawner::Spawner;
use ed25519_dalek::VerifyingKey;
use futures::FutureExt;
use redis::aio::ConnectionManager;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;

/// The rootless-Podman adapter implementing the [`crate::executor::Executor`]
/// port. Owns its own Redis connection (so the port carries no
/// `&mut ConnectionManager`), the daemon's verifying key for the spawner's
/// permit check, and an in-process registry of terminal outcomes keyed by
/// agent id.
#[derive(Clone)]
pub struct LocalPodmanExecutor {
    conn: ConnectionManager,
    verifying_key: VerifyingKey,
    outcomes: Arc<Mutex<HashMap<String, orchestrator_types::RunOutcome>>>,
    /// The container-lifecycle spawner each pass delegates to. Defaults to
    /// the production `PodmanSpawner`; `with_spawner` injects an alternative
    /// (the two-pass recon behavior test injects a recording double).
    spawner: Arc<dyn Spawner>,
}

impl LocalPodmanExecutor {
    #[must_use]
    pub fn new(conn: ConnectionManager, verifying_key: VerifyingKey) -> Self {
        Self {
            conn,
            verifying_key,
            outcomes: Arc::new(Mutex::new(HashMap::new())),
            spawner: Arc::new(crate::spawner::PodmanSpawner::new()),
        }
    }

    /// Test/composition constructor that injects an alternative `Spawner` —
    /// the two-pass recon behavior test injects a recording spawner to pin
    /// the per-pass `:ro`/`:rw` + `suppress_fsm_events` wiring.
    #[must_use]
    pub fn with_spawner(
        conn: ConnectionManager,
        verifying_key: VerifyingKey,
        spawner: Arc<dyn Spawner>,
    ) -> Self {
        Self {
            conn,
            verifying_key,
            outcomes: Arc::new(Mutex::new(HashMap::new())),
            spawner,
        }
    }
}

/// One pass of the coder two-pass recon lifecycle. File-private — an
/// implementation detail of `dispatch`; no `pub`, no spec H2.
struct PassPlan {
    /// Whether the workspace mount for this pass is `:ro`.
    workspace_readonly: bool,
    /// Whether this pass's spawn + terminal trace events are suppressed
    /// from the FSM/projector.
    suppress_fsm_events: bool,
}

/// Pure pass planner: `recon_phase == true` yields a `:ro` FSM-suppressed
/// recon pass followed by the canonical `:rw` write pass; otherwise a single
/// `:rw` write pass identical to the pre-recon behavior. File-private — no
/// `pub`, no spec H2.
fn plan_passes(recon_phase: bool) -> Vec<PassPlan> {
    if recon_phase {
        vec![
            PassPlan {
                workspace_readonly: true,
                suppress_fsm_events: true,
            },
            PassPlan {
                workspace_readonly: false,
                suppress_fsm_events: false,
            },
        ]
    } else {
        vec![PassPlan {
            workspace_readonly: false,
            suppress_fsm_events: false,
        }]
    }
}

#[async_trait::async_trait]
impl crate::executor::Executor for LocalPodmanExecutor {
    /// Run the role to completion SYNCHRONOUSLY (the LocalPodman shape):
    /// resolve the role record, wrap `PodmanSpawner::run_agent` to spawn +
    /// stream + enforce the permit + collect the verdict, store the terminal
    /// outcome in the registry, then return the reattach handle.
    /// `await_outcome` returns that stored outcome. A future async dispatch
    /// (returning the handle before the run finishes) is out of scope here.
    async fn dispatch(
        &self,
        spec: orchestrator_types::RoleSpec,
    ) -> orchestrator_infra::Result<orchestrator_types::RunHandle> {
        let mut conn = self.conn.clone();
        let role = orchestrator_infra::redis_io::fetch_role(
            &mut conn,
            &spec.role_kind.name,
            spec.role_kind.version,
        )
        .await?;

        let ws = if role.workspace_mount.is_some() {
            Some(crate::workspace::for_brief(&spec.brief.id))
        } else {
            None
        };

        // Coder two-pass recon lifecycle: `recon_phase == true` runs a
        // `:ro` FSM-suppressed recon pass before the canonical `:rw` write
        // pass; otherwise a single `:rw` pass identical to the pre-recon
        // behavior. The LAST pass's outcome is the canonical one stored for
        // `await_outcome`; earlier (recon) pass outcomes are discarded.
        // Short-circuit on the first pass's `?` error — a failed recon boot
        // MUST NOT fall through to the write pass (this `?` is intentional).
        let passes = plan_passes(role.recon_phase);
        let mut outcome: Option<crate::spawner::AgentOutcome> = None;
        for pass in passes {
            // Per-pass role: only the workspace mount's read-only flag
            // differs between recon and write passes. Clone so the fetched
            // role is untouched across passes.
            let mut pass_role = role.clone();
            if let Some(wm) = pass_role.workspace_mount.as_mut() {
                wm.readonly = pass.workspace_readonly;
            }

            // Construct the per-brief state projector per pass and thread it
            // through RunAgentCtx so `spawner::preflight`'s SHA-mismatch
            // failure path can record the terminal verdict without opening a
            // sibling RedisStateProjector inline (the layer violation #1040
            // closes). Mirrors the CP-8 RedisTraceWriter clone-discipline
            // pattern: one owned construction at the boundary, no
            // Arc<Mutex<>> needed.
            let projector: Box<dyn crate::lifecycle_ports::StateProjector + Send> =
                Box::new(crate::lifecycle_redis::RedisStateProjector::new(
                    conn.clone(),
                    spec.brief.id.clone(),
                ));
            let ctx = crate::spawner::RunAgentCtx {
                brief: &spec.brief,
                role: &pass_role,
                permit: &spec.permit,
                verifying_key: &self.verifying_key,
                team_context: &spec.team_context,
                workspace: ws.as_ref(),
                profile: spec.profile.as_ref(),
                default_forge_host: spec.default_forge_host.as_deref(),
                default_cluster_window_seconds: spec.default_cluster_window_seconds,
                projector,
                suppress_fsm_events: pass.suppress_fsm_events,
            };
            outcome = Some(self.spawner.run_agent(ctx, &mut conn).await?);
        }
        // `plan_passes` always yields at least one pass, so `outcome` is
        // `Some` here. Propagate a structured error rather than panic on the
        // unreachable empty-plan path — no production `.expect()`.
        let outcome = outcome.ok_or_else(|| {
            orchestrator_infra::Error::Spawn(format!(
                "plan_passes yielded no pass for brief {} role {}",
                spec.brief.id, spec.role_kind.name
            ))
        })?;

        // Drop AgentOutcome.outbox — downstream routing reads the trace
        // (per daemon.rs), not this record.
        let crate::spawner::AgentHandle {
            agent_id,
            container_name,
        } = outcome.handle;
        let handle = orchestrator_types::RunHandle {
            brief_id: spec.brief.id,
            agent_id: agent_id.clone(),
            container_name,
        };
        self.outcomes.lock().await.insert(
            agent_id,
            orchestrator_types::RunOutcome {
                handle: handle.clone(),
                verdict: outcome.verdict,
            },
        );
        Ok(handle)
    }

    fn events(&self, handle: &orchestrator_types::RunHandle) -> crate::executor::EventStream {
        let mut conn = self.conn.clone();
        let stream_key = format!("agentry:brief:{}:trace", handle.brief_id.0);
        let want_agent = handle.agent_id.clone();
        let fut = async move {
            let entries = orchestrator_infra::redis_io::xrange(&mut conn, &stream_key, "-", "+")
                .await
                .unwrap_or_default();
            let mut out = Vec::with_capacity(entries.len());
            for entry in entries {
                let entry_agent = entry
                    .fields
                    .get("agent")
                    .and_then(orchestrator_infra::redis_io::redis_value_as_str)
                    .unwrap_or_default();
                if entry_agent != want_agent {
                    continue;
                }
                let Some(body) = entry
                    .fields
                    .get("event")
                    .and_then(orchestrator_infra::redis_io::redis_value_as_str)
                else {
                    continue;
                };
                if let Ok(ev) = serde_json::from_str::<orchestrator_types::Event>(&body) {
                    out.push(ev);
                }
            }
            futures::stream::iter(out)
        };
        Box::pin(fut.flatten_stream())
    }

    async fn signal(
        &self,
        handle: &orchestrator_types::RunHandle,
        sig: orchestrator_types::RunSignal,
    ) -> orchestrator_infra::Result<()> {
        match sig {
            orchestrator_types::RunSignal::Abort => {
                match orchestrator_infra::runtime_registry::kill(&handle.brief_id).await {
                    Ok(()) => Ok(()),
                    // Container already exited — abort is a no-op success.
                    Err(orchestrator_infra::Error::NotFound { .. }) => Ok(()),
                    Err(e) => Err(e),
                }
            }
        }
    }

    async fn await_outcome(
        &self,
        handle: &orchestrator_types::RunHandle,
    ) -> orchestrator_infra::Result<orchestrator_types::RunOutcome> {
        self.outcomes
            .lock()
            .await
            .get(&handle.agent_id)
            .cloned()
            .ok_or_else(|| orchestrator_infra::Error::NotFound {
                kind: "run outcome",
                key: handle.agent_id.clone(),
            })
    }
}
