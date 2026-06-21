//! orchestratord — the daemon binary.
//! Reads briefs from Redis, spawns agent containers, records verdicts.

use ed25519_dalek::SigningKey;
use execution_podman::LocalPodmanExecutor;
use orchestrator_infra::redis_io;
use orchestrator_infra::{Config, Error};
use orchestrator_runtime::daemon;
use orchestrator_runtime::executor::Executor;
use orchestrator_runtime::instance_lock::InstanceLock;
use orchestrator_runtime::lifecycle_ports::{EventSource, StateProjector};
use orchestrator_runtime::lifecycle_redis::{
    RedisEventSource, RedisStateProjector, RedisTraceWriter,
};
use orchestrator_runtime::reaper_ports::{BriefInventory, ReaperSink};
use orchestrator_runtime::reaper_redis::{RedisInventory, RedisReaperSink};
use orchestrator_types::{BriefId, BuildProvenance, SubstrateClass, MARKER_KEY};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::sync::Arc;

/// Second argument is the topology entry-node role name (S2: threaded from
/// `derive_entry_node` so the translator keys spawn events on node identity).
type EventSourceFactory = Arc<dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync>;
type StateProjectorFactory = Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>;

#[tokio::main]
async fn main() -> orchestrator_infra::Result<()> {
    init_tracing();
    let cfg = Config::load()?;
    tracing::info!(
        dashboard_port = cfg.dashboard.port,
        "orchestratord starting"
    );

    // Acquire the exclusive instance lock BEFORE the first side effect
    // (Redis connection + build_provenance write). A doomed second daemon
    // must not overwrite the live daemon's marker or double-consume streams.
    // The lock is released by the OS when this process exits — cleanly or
    // via crash — so a failed predecessor cannot brick the next boot.
    // Ten-second bounded wait tolerates a just-signalled predecessor that
    // has not yet released its flock (the `just redeploy` handoff window).
    let _instance_lock = InstanceLock::acquire(resolve_state_dir(&cfg)?, 10).await?;

    // L.3a: build the per-brief lifecycle adapter factories. Each factory
    // captures a shared ConnectionManager and returns a fresh adapter
    // bound to the brief id at dispatch time. The daemon spawns the
    // resulting projector task alongside the legacy role-chain.
    let conn_for_factories = redis_io::connect(&cfg.redis).await?;
    write_build_provenance_marker(conn_for_factories.clone()).await?;
    // #1969: a pending-redeploy admission hold persists across daemon restarts
    // (the marker is a redis key, not in-memory state). The intake loop's hold
    // fast path is silent forever after the first quiescence line, so a boot
    // that inherits an old hold gives the operator no signal that the daemon
    // is parked. Announce any pre-existing marker loudly at boot, flagging a
    // stale one as suspect. Best-effort + never auto-deleted: surfacing the
    // marker is the fix, not silently clearing a hold the operator owns.
    announce_pending_redeploy_marker(conn_for_factories.clone()).await;
    let (event_source_factory, state_projector_factory) =
        build_lifecycle_factories(conn_for_factories);

    // RFC v4 step 3: signing key load + executor + reaper adapters are
    // constructed in the binary (composition root) and bundled into a
    // `DaemonAdapters` value passed into `daemon::run`. The lib must
    // not touch the filesystem for keys and must not construct infra
    // adapters.
    let (signing_key, verifying_key) = load_keys(&cfg)?;
    let executor = build_executor(&cfg, *verifying_key).await?;
    let (reaper_inventory, reaper_sink) =
        build_reaper_adapters(&cfg, Arc::clone(&executor)).await?;
    let quiescence_inventory = build_quiescence_inventory(&cfg).await?;
    let forge_http_client = reqwest::Client::builder()
        .danger_accept_invalid_certs(cfg.forge.tls_insecure)
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| Error::Config(format!("forge_client build failed: {e}")))?;
    let forge_port =
        orchestrator_runtime::repo_resolution::new_reqwest_forge_port(forge_http_client);
    let adapters = daemon::DaemonAdapters {
        signing_key,
        executor,
        reaper_inventory,
        reaper_sink,
        forge_port,
        quiescence_inventory,
    };

    spawn_optional_tasks(&cfg, &adapters.signing_key).await?;

    daemon::run(
        &cfg,
        event_source_factory,
        state_projector_factory,
        adapters,
    )
    .await
}

/// Spawn the optional background tasks controlled by feature flags.
///
/// Dreaming, mission, and the meta_captain_dispatcher are all gated on
/// runtime config. Grouping them here removes the conditional branches
/// from `main`, keeping `main`'s cognitive complexity in check.
async fn spawn_optional_tasks(
    cfg: &Config,
    signing_key: &Arc<SigningKey>,
) -> orchestrator_infra::Result<()> {
    if cfg.dreaming.enabled {
        spawn_dreaming_tasks(cfg, Arc::clone(signing_key)).await?;
    }
    if cfg.mission.enabled && !cfg.mission.engagements.is_empty() {
        spawn_mission_tasks(cfg).await?;
    }
    // meta_captain_dispatcher runs when dreaming OR mission is enabled:
    // dreaming publishes FleetIdle/RoutineTick/BriefFailed triggers;
    // mission publishes CaptainTick envelopes. Either path requires the
    // dispatcher to be running so its plain cursor can consume them.
    // The gate function returns exactly one label (never both-spawned),
    // ruling out the double-consume risk a plain-cursor reader would incur.
    if let Some(gate) = orchestrator_runtime::meta_captain_dispatcher::dispatcher_boot_gate(
        cfg.dreaming.enabled,
        cfg.mission.enabled,
    ) {
        let dispatcher_conn = redis_io::connect(&cfg.redis).await?;
        spawn_meta_captain_dispatcher(dispatcher_conn, (**signing_key).clone());
        tracing::info!(gate, "meta_captain_dispatcher spawned");
    }
    Ok(())
}

fn resolve_state_dir(cfg: &Config) -> orchestrator_infra::Result<&std::path::Path> {
    cfg.state
        .path
        .parent()
        .ok_or_else(|| Error::Config("state.path has no parent directory".into()))
}

/// Load the ed25519 signing key from `cfg.signing.key_path` and derive
/// the verifying key. Both are wrapped in `Arc` so the daemon can share
/// them across the brief loop, the per-brief dispatch tasks, and the
/// executor adapter (which holds the verifier for per-event verification).
///
/// RFC v4 step 3: moved out of `daemon::boot` so the lib never touches
/// the filesystem for keys.
fn load_keys(
    cfg: &Config,
) -> orchestrator_infra::Result<(Arc<SigningKey>, Arc<ed25519_dalek::VerifyingKey>)> {
    let key_path = &cfg.signing.key_path;
    if !key_path.exists() {
        return Err(Error::Config(format!(
            "signing key not found at {}. Run `orchestrator key-gen` first.",
            key_path.display()
        )));
    }
    let signing_key = Arc::new(orchestrator_runtime::permit::load_signing_key(key_path)?);
    let verifying_key = Arc::new(signing_key.verifying_key());
    tracing::info!(key = %key_path.display(), "signing key loaded");
    Ok((signing_key, verifying_key))
}

/// Construct the workload `Executor` adapter SELECTED from the daemon's declared
/// `substrate_class` — the executor is a parameter (data), never a hardcoded
/// backend. An undeclared or not-yet-wired substrate fails loudly; there is no
/// silent podman default. Today only the Podman arm is implemented; a future
/// backend (K3s / Nomad / …) is a new arm fed by the same declared value behind
/// the `Executor` port (RFC-declarative-workloads §5). RFC v4 step 3: moved out
/// of `daemon::boot` so the lib never constructs infra adapters and the
/// executor's connection allocation is visible at the composition root.
async fn build_executor(
    cfg: &Config,
    verifying_key: ed25519_dalek::VerifyingKey,
) -> orchestrator_infra::Result<Arc<dyn Executor + Send + Sync + 'static>> {
    match cfg.substrate_class {
        Some(SubstrateClass::Podman) => {
            let executor_conn = redis_io::connect(&cfg.redis).await?;
            // The composition root is the one place that names the concrete
            // `RedisTraceWriter`: it injects a per-use factory so the executor and
            // spawner depend only on the kernel `TraceWriter` port (the
            // execution-context crate-cut, RFC-orchestration-substrate §10).
            let trace_writer_factory: execution_podman::spawner::TraceWriterFactory =
                Arc::new(|conn| {
                    Box::new(RedisTraceWriter::new(conn))
                        as Box<dyn orchestrator_types::TraceWriter + Send>
                });
            // Thread the configured workspace root from the composition root into
            // the adapter (RFC-provisioning §11 back-dep inversion). This is the
            // same value `daemon::run` feeds `workspace::init`, so the adapter
            // derives each brief's `BriefWorkspace` + `.clones` mount without
            // reaching back into `orchestrator-runtime`'s process-global
            // `workspace::root()`.
            Ok(Arc::new(LocalPodmanExecutor::new(
                executor_conn,
                verifying_key,
                cfg.workspace.workspace_root.clone(),
                trace_writer_factory,
            )))
        }
        Some(other) => Err(Error::Config(format!(
            "substrate_class `{other:?}` is declared but not wired — only `podman` is implemented today"
        ))),
        None => Err(Error::Config(
            "substrate_class is undeclared — declare it in agentry.toml (only `podman` is wired \
             today); the executor is selected from declared data, never defaulted to a runtime"
                .to_string(),
        )),
    }
}

/// Construct the reaper inventory + sink adapters on a dedicated Redis
/// connection. RFC v4 step 3: moved out of `daemon::boot`. The
/// connection-ownership invariant (#748) is preserved: the reaper's
/// non-blocking SCAN/GET/XINFO/DEL sweeps run on a connection that is
/// NOT shared with the dispatch loop's continuous blocking XREAD.
async fn build_reaper_adapters(
    cfg: &Config,
    executor: Arc<dyn Executor + Send + Sync + 'static>,
) -> orchestrator_infra::Result<(
    Box<dyn BriefInventory + Send + Sync + 'static>,
    Box<dyn ReaperSink + Send + Sync + 'static>,
)> {
    let reaper_conn = redis_io::connect(&cfg.redis).await?;
    let inventory: Box<dyn BriefInventory + Send + Sync + 'static> =
        Box::new(RedisInventory::new(reaper_conn.clone()));
    let sink: Box<dyn ReaperSink + Send + Sync + 'static> =
        Box::new(RedisReaperSink::new(reaper_conn, executor));
    Ok((inventory, sink))
}

/// Build the `BriefInventory` adapter used by the pending-redeploy quiescence
/// scan in the intake loop. Opens a dedicated connection so the SCAN/GET calls
/// do not share the reaper's connection or the dispatch loop's connection.
async fn build_quiescence_inventory(
    cfg: &Config,
) -> orchestrator_infra::Result<Box<dyn BriefInventory + Send + Sync + 'static>> {
    let conn = redis_io::connect(&cfg.redis).await?;
    Ok(Box::new(RedisInventory::new(conn)))
}

fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "orchestrator_runtime=info,info".into()),
        )
        .init();
}

/// Write the build-provenance marker (Slice A of EPIC #635). Invariants:
///   - Written BEFORE `daemon::run` enters its brief intake loop (placement)
///   - Atomic SET (Redis `SET` is atomic, cardinality-1)
///   - In-process `await?` ordering (timing/ordering guarantee)
///   - SET failure aborts daemon startup via `?` propagation
async fn write_build_provenance_marker(
    mut conn: ConnectionManager,
) -> orchestrator_infra::Result<()> {
    let prov = BuildProvenance::current();
    let body = serde_json::to_string(&prov)?;
    let _: () = conn.set(MARKER_KEY, body.as_str()).await?;
    tracing::info!(
        sha = %prov.sha,
        built_at = %prov.built_at,
        version = %prov.version,
        "build_provenance marker written"
    );
    Ok(())
}

/// Announce any pre-existing pending-redeploy admission hold at boot (#1969).
///
/// The marker is a redis key, so an admission hold survives a daemon restart.
/// The intake loop's hold fast path is silent forever after the first
/// quiescence line (deduped via `quiesced_at`, including across restarts), so a
/// daemon that boots into an inherited hold would otherwise give the operator
/// no signal that intake is parked. This logs the marker loudly — sha, targets,
/// age, quiescence — and flags a hold older than the staleness threshold as
/// suspect. Best-effort (a read error is logged, not fatal) and the marker is
/// NEVER auto-deleted: the operator owns the hold lifecycle, surfacing it is the
/// fix.
async fn announce_pending_redeploy_marker(mut conn: ConnectionManager) {
    let marker = match redis_io::read_pending_redeploy(&mut conn).await {
        Ok(Some(m)) => m,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = %e, "boot: pending-redeploy marker read failed (non-fatal)");
            return;
        }
    };
    let now = orchestrator_types::now();
    let age_seconds = marker.age_seconds(now);
    if marker.is_stale(now) {
        tracing::warn!(
            merged_base_sha = %marker.merged_base_sha,
            redeploy_targets = ?marker.targets,
            requested_at = %marker.requested_at,
            quiesced_at = ?marker.quiesced_at,
            age_seconds = age_seconds,
            stale_after_seconds = orchestrator_types::PENDING_REDEPLOY_STALE_AFTER_SECONDS,
            "boot: SUSPECT-STALE pending-redeploy hold inherited — intake is parked; \
             run `just redeploy` or `captain pending-redeploy cancel`",
        );
    } else {
        tracing::info!(
            merged_base_sha = %marker.merged_base_sha,
            redeploy_targets = ?marker.targets,
            requested_at = %marker.requested_at,
            quiesced_at = ?marker.quiesced_at,
            age_seconds = age_seconds,
            "boot: pending-redeploy hold inherited — intake paused until redeploy or cancel",
        );
    }
}

/// Build the per-brief lifecycle adapter factories. The shared
/// `ConnectionManager` is an Arc-wrapped handle; each captured clone is a
/// refcount bump, not a heap copy.
fn build_lifecycle_factories(
    conn: ConnectionManager,
) -> (EventSourceFactory, StateProjectorFactory) {
    let event_conn = conn.clone();
    let event_source_factory: EventSourceFactory = Arc::new(move |brief_id, entry_node| {
        Box::new(RedisEventSource::new(
            event_conn.clone(),
            brief_id,
            entry_node,
        ))
    });
    let projector_conn = conn;
    let state_projector_factory: StateProjectorFactory = Arc::new(move |brief_id| {
        Box::new(RedisStateProjector::new(projector_conn.clone(), brief_id))
    });
    (event_source_factory, state_projector_factory)
}

/// Spawn the three dreaming-subsystem background tasks that remain gated on
/// `dreaming.enabled`: dream_listener, routine_tick_scheduler, and
/// fleet_idle_tracker. meta_captain_dispatcher is NOT spawned here; it is
/// spawned at the call-site in main via `dispatcher_boot_gate` because its
/// spawn condition is dreaming-enabled OR mission-enabled.
///
/// RFC v4 step 3: the signing key is passed in (cloned from
/// `DaemonAdapters::signing_key`) so the composition root's `load_keys`
/// remains the single key-load site. The previous two inline
/// `permit::load_signing_key(&cfg.signing.key_path)` calls were a
/// split-brain seed — see adversarial review of PR #1045 Finding 3.
async fn spawn_dreaming_tasks(
    cfg: &Config,
    signing_key: Arc<SigningKey>,
) -> orchestrator_infra::Result<()> {
    let listener_conn = redis_io::connect(&cfg.redis).await?;
    spawn_dream_listener(listener_conn, (*signing_key).clone());

    let routine_cron = cfg.dreaming.routine_cron.clone();
    let scheduler_conn = redis_io::connect(&cfg.redis).await?;
    tracing::info!(cron = %routine_cron, "routine_tick_scheduler spawned");
    spawn_routine_tick_scheduler(scheduler_conn, routine_cron);

    let idle_seconds = cfg.dreaming.idle_seconds;
    let tracker_conn = redis_io::connect(&cfg.redis).await?;
    spawn_fleet_idle_tracker(tracker_conn, idle_seconds);
    tracing::info!(idle_seconds, "fleet_idle_tracker spawned");
    Ok(())
}

fn spawn_dream_listener(conn: ConnectionManager, signing_key: SigningKey) {
    tokio::spawn(async move {
        if let Err(e) =
            orchestrator_runtime::dream_listener::run_dream_listener(conn, signing_key).await
        {
            tracing::error!(error = ?e, "dream_listener exited with error");
        }
    });
    tracing::info!("dream_listener spawned (AGENTRY_DREAMING__ENABLED=true)");
}

fn spawn_routine_tick_scheduler(conn: ConnectionManager, cron_spec: String) {
    tokio::spawn(async move {
        let log_cron = cron_spec.clone();
        if let Err(e) = orchestrator_runtime::routine_tick_scheduler::run_routine_tick_scheduler(
            conn, cron_spec,
        )
        .await
        {
            tracing::error!(
                error = %e,
                cron = %log_cron,
                "routine_tick_scheduler exited with error"
            );
        }
    });
}

fn spawn_fleet_idle_tracker(conn: ConnectionManager, idle_seconds: u64) {
    tokio::spawn(async move {
        if let Err(e) =
            orchestrator_runtime::fleet_idle_tracker::run_fleet_idle_tracker(conn, idle_seconds)
                .await
        {
            tracing::error!(
                error = %e,
                idle_seconds,
                "fleet_idle_tracker exited with error"
            );
        }
    });
}

fn spawn_meta_captain_dispatcher(conn: ConnectionManager, signing_key: SigningKey) {
    tokio::spawn(async move {
        if let Err(e) = orchestrator_runtime::meta_captain_dispatcher::run_meta_captain_dispatcher(
            conn,
            signing_key,
        )
        .await
        {
            tracing::error!(
                error = %e,
                "meta_captain_dispatcher exited with error"
            );
        }
    });
}

/// Spawn the captain tick scheduler when `cfg.mission.enabled` is true and
/// engagements are declared. Allocates its own Redis connection so the
/// per-brief connection is not shared with the scheduler loop.
async fn spawn_mission_tasks(cfg: &Config) -> orchestrator_infra::Result<()> {
    let scheduler_conn = redis_io::connect(&cfg.redis).await?;
    let cron_spec = cfg.mission.routine_cron.clone();
    let engagements = cfg.mission.engagements.clone();
    tracing::info!(
        cron = %cron_spec,
        engagements = engagements.len(),
        "captain_tick_scheduler spawning"
    );
    spawn_captain_tick_scheduler(scheduler_conn, cron_spec, engagements);
    Ok(())
}

fn spawn_captain_tick_scheduler(
    conn: ConnectionManager,
    cron_spec: String,
    engagements: Vec<orchestrator_infra::MissionEngagement>,
) {
    tokio::spawn(async move {
        let log_cron = cron_spec.clone();
        if let Err(e) = orchestrator_runtime::captain_tick_scheduler::run_captain_tick_scheduler(
            conn,
            cron_spec,
            engagements,
        )
        .await
        {
            tracing::error!(
                error = %e,
                cron = %log_cron,
                "captain_tick_scheduler exited with error"
            );
        }
    });
}
