//! orchestratord — the daemon binary.
//! Reads briefs from Redis, spawns agent containers, records verdicts.

use ed25519_dalek::SigningKey;
use orchestrator_infra::redis_io;
use orchestrator_infra::Config;
use orchestrator_runtime::daemon;
use orchestrator_runtime::lifecycle_ports::{EventSource, StateProjector};
use orchestrator_runtime::lifecycle_redis::{RedisEventSource, RedisStateProjector};
use orchestrator_types::{BriefId, BuildProvenance, MARKER_KEY};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::sync::Arc;

type EventSourceFactory = Arc<dyn Fn(BriefId) -> Box<dyn EventSource + Send> + Send + Sync>;
type StateProjectorFactory = Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>;

#[tokio::main]
async fn main() -> orchestrator_infra::Result<()> {
    init_tracing();
    let cfg = Config::load()?;
    tracing::info!(
        dashboard_port = cfg.dashboard.port,
        "orchestratord starting"
    );

    // L.3a: build the per-brief lifecycle adapter factories. Each factory
    // captures a shared ConnectionManager and returns a fresh adapter
    // bound to the brief id at dispatch time. The daemon spawns the
    // resulting projector task alongside the legacy role-chain.
    let conn_for_factories = redis_io::connect(&cfg.redis).await?;
    write_build_provenance_marker(conn_for_factories.clone()).await?;
    let (event_source_factory, state_projector_factory) =
        build_lifecycle_factories(conn_for_factories);

    if cfg.dreaming.enabled {
        spawn_dreaming_tasks(&cfg).await?;
    }

    daemon::run(&cfg, event_source_factory, state_projector_factory).await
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

/// Build the per-brief lifecycle adapter factories. The shared
/// `ConnectionManager` is an Arc-wrapped handle; each captured clone is a
/// refcount bump, not a heap copy.
fn build_lifecycle_factories(
    conn: ConnectionManager,
) -> (EventSourceFactory, StateProjectorFactory) {
    let event_conn = conn.clone();
    let event_source_factory: EventSourceFactory =
        Arc::new(move |brief_id| Box::new(RedisEventSource::new(event_conn.clone(), brief_id)));
    let projector_conn = conn;
    let state_projector_factory: StateProjectorFactory = Arc::new(move |brief_id| {
        Box::new(RedisStateProjector::new(projector_conn.clone(), brief_id))
    });
    (event_source_factory, state_projector_factory)
}

/// Spawn the four background tasks that constitute the dreaming subsystem:
/// dream_listener, routine_tick_scheduler, fleet_idle_tracker, and
/// meta_captain_dispatcher. Each opens its own Redis connection so the
/// per-brief connection isn't shared across long-running background loops.
async fn spawn_dreaming_tasks(cfg: &Config) -> orchestrator_infra::Result<()> {
    let listener_conn = redis_io::connect(&cfg.redis).await?;
    let signing_key = orchestrator_runtime::permit::load_signing_key(&cfg.signing.key_path)?;
    spawn_dream_listener(listener_conn, signing_key);

    let routine_cron = cfg.dreaming.routine_cron.clone();
    let scheduler_conn = redis_io::connect(&cfg.redis).await?;
    tracing::info!(cron = %routine_cron, "routine_tick_scheduler spawned");
    spawn_routine_tick_scheduler(scheduler_conn, routine_cron);

    let idle_seconds = cfg.dreaming.idle_seconds;
    let tracker_conn = redis_io::connect(&cfg.redis).await?;
    spawn_fleet_idle_tracker(tracker_conn, idle_seconds);

    let dispatcher_conn = redis_io::connect(&cfg.redis).await?;
    let dispatcher_signing = orchestrator_runtime::permit::load_signing_key(&cfg.signing.key_path)?;
    spawn_meta_captain_dispatcher(dispatcher_conn, dispatcher_signing);
    tracing::info!(
        idle_seconds,
        "fleet_idle_tracker + meta_captain_dispatcher spawned"
    );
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
