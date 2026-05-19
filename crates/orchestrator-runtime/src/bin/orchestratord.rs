//! orchestratord — the daemon binary.
//! Reads briefs from Redis, spawns agent containers, records verdicts.

use orchestrator_runtime::lifecycle_ports::{EventSource, StateProjector};
use orchestrator_runtime::lifecycle_redis::{RedisEventSource, RedisStateProjector};
use orchestrator_runtime::redis_io;
use orchestrator_runtime::{daemon, Config};
use orchestrator_types::{BriefId, BuildProvenance, MARKER_KEY};
use redis::AsyncCommands;
use std::sync::Arc;

#[tokio::main]
async fn main() -> orchestrator_runtime::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "orchestrator_runtime=info,info".into()),
        )
        .init();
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

    // Build-provenance marker (Slice A of EPIC #635). Invariants:
    //   - Written BEFORE `daemon::run` enters its brief intake loop (placement)
    //   - Atomic SET (Redis `SET` is atomic, cardinality-1)
    //   - In-process `await?` ordering (timing/ordering guarantee)
    //   - SET failure aborts daemon startup via `?` propagation
    {
        let prov = BuildProvenance::current();
        let body = serde_json::to_string(&prov)?;
        let mut marker_conn = conn_for_factories.clone();
        let _: () = marker_conn.set(MARKER_KEY, body.as_str()).await?;
        tracing::info!(
            sha = %prov.sha,
            built_at = %prov.built_at,
            version = %prov.version,
            "build_provenance marker written"
        );
    }

    let event_conn = conn_for_factories.clone();
    let event_source_factory: Arc<dyn Fn(BriefId) -> Box<dyn EventSource + Send> + Send + Sync> =
        Arc::new(move |brief_id| Box::new(RedisEventSource::new(event_conn.clone(), brief_id)));
    let projector_conn = conn_for_factories;
    let state_projector_factory: Arc<
        dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync,
    > = Arc::new(move |brief_id| {
        Box::new(RedisStateProjector::new(projector_conn.clone(), brief_id))
    });

    let dreaming_enabled = std::env::var("AGENTRY_DREAMING__ENABLED")
        .ok()
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes"));
    if dreaming_enabled {
        let listener_conn = redis_io::connect(&cfg.redis).await?;
        let signing_key = orchestrator_runtime::permit::load_signing_key(&cfg.signing.key_path)?;
        tokio::spawn(async move {
            if let Err(e) =
                orchestrator_runtime::dream_listener::run_dream_listener(listener_conn, signing_key)
                    .await
            {
                tracing::error!(error = ?e, "dream_listener exited with error");
            }
        });
        tracing::info!("dream_listener spawned (AGENTRY_DREAMING__ENABLED=true)");

        let routine_cron = std::env::var("AGENTRY_DREAMING__ROUTINE_CRON")
            .unwrap_or_else(|_| "0 2 * * *".to_string());
        let scheduler_conn = redis_io::connect(&cfg.redis).await?;
        let scheduler_cron = routine_cron.clone();
        tokio::spawn(async move {
            if let Err(e) =
                orchestrator_runtime::routine_tick_scheduler::run_routine_tick_scheduler(
                    scheduler_conn,
                    scheduler_cron.clone(),
                )
                .await
            {
                tracing::error!(
                    error = %e,
                    cron = %scheduler_cron,
                    "routine_tick_scheduler exited with error"
                );
            }
        });
        tracing::info!(
            cron = %routine_cron,
            "routine_tick_scheduler spawned"
        );

        let idle_seconds = std::env::var("AGENTRY_DREAMING__IDLE_SECONDS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(600);
        let tracker_conn = redis_io::connect(&cfg.redis).await?;
        tokio::spawn(async move {
            if let Err(e) = orchestrator_runtime::fleet_idle_tracker::run_fleet_idle_tracker(
                tracker_conn,
                idle_seconds,
            )
            .await
            {
                tracing::error!(
                    error = %e,
                    idle_seconds,
                    "fleet_idle_tracker exited with error"
                );
            }
        });

        let dispatcher_conn = redis_io::connect(&cfg.redis).await?;
        let dispatcher_signing =
            orchestrator_runtime::permit::load_signing_key(&cfg.signing.key_path)?;
        tokio::spawn(async move {
            if let Err(e) =
                orchestrator_runtime::meta_captain_dispatcher::run_meta_captain_dispatcher(
                    dispatcher_conn,
                    dispatcher_signing,
                )
                .await
            {
                tracing::error!(
                    error = %e,
                    "meta_captain_dispatcher exited with error"
                );
            }
        });
        tracing::info!(
            idle_seconds,
            "fleet_idle_tracker + meta_captain_dispatcher spawned"
        );
    }

    daemon::run(&cfg, event_source_factory, state_projector_factory).await
}
