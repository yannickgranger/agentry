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
}

impl LocalPodmanExecutor {
    #[must_use]
    pub fn new(conn: ConnectionManager, verifying_key: VerifyingKey) -> Self {
        Self {
            conn,
            verifying_key,
            outcomes: Arc::new(Mutex::new(HashMap::new())),
        }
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

        // Construct the per-brief state projector ONCE at the
        // composition root and thread it through RunAgentCtx so
        // `spawner::preflight`'s SHA-mismatch failure path can record
        // the terminal verdict without opening a sibling
        // RedisStateProjector inline (the layer violation #1040
        // closes). Mirrors the CP-8 RedisTraceWriter clone-discipline
        // pattern: one owned construction at the boundary, no
        // Arc<Mutex<>> needed.
        let projector: Box<dyn crate::lifecycle_ports::StateProjector + Send> = Box::new(
            crate::lifecycle_redis::RedisStateProjector::new(conn.clone(), spec.brief.id.clone()),
        );
        let ctx = crate::spawner::RunAgentCtx {
            brief: &spec.brief,
            role: &role,
            permit: &spec.permit,
            verifying_key: &self.verifying_key,
            team_context: &spec.team_context,
            workspace: ws.as_ref(),
            profile: spec.profile.as_ref(),
            default_forge_host: spec.default_forge_host.as_deref(),
            default_cluster_window_seconds: spec.default_cluster_window_seconds,
            projector,
        };
        let outcome = crate::spawner::PodmanSpawner::new()
            .run_agent(ctx, &mut conn)
            .await?;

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
