//! Brief-sequencer helpers relocated out of daemon.rs (RFC daemon-marker-promotion Step 7).

use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_types::{Brief, BriefId};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::daemon::{DaemonAdapters, DaemonContext};
use crate::lifecycle_ports::{EventSource, StateProjector};
use crate::workspace::{self, BriefWorkspace};
use crate::{daemon_resume, fsm_merge_status, projector, reaper_ports, state};

/// Pure inner: resolve the daemon's work-root directory from explicit inputs.
///
/// Precedence: explicit env-var value, then `$HOME/.local/share/agentry/work`,
/// then `/tmp/agentry-work`. Pulled out as a pure function so integration tests can
/// exercise the precedence rules without mutating process env.
pub fn default_work_root_inner(
    env_var: Option<String>,
    home: Option<String>,
) -> std::path::PathBuf {
    if let Some(s) = env_var {
        if !s.is_empty() {
            return std::path::PathBuf::from(s);
        }
    }
    if let Some(h) = home {
        if !h.is_empty() {
            return std::path::PathBuf::from(h).join(".local/share/agentry/work");
        }
    }
    std::path::PathBuf::from("/tmp/agentry-work")
}

/// Public wrapper: return the work root from the typed [`Config`].
pub fn default_work_root(cfg: &orchestrator_infra::Config) -> std::path::PathBuf {
    cfg.workspace.work_root.clone()
}

/// Default rule for the daemon's intake cursor. A persisted cursor (`Some`)
/// resumes the intake loop after the last consumed brief, closing the
/// restart/boot-window gap (#712). An absent cursor (`None` — first-ever boot,
/// or a transient GET error the caller already mapped to `None`) falls back to
/// `"$"` (only-new). The fallback MUST be `"$"`, NEVER `"0-0"`: defaulting to
/// `"0-0"` would re-intake every historical brief on first boot and storm the
/// pipeline.
///
/// Pure (no I/O) so the default is unit-testable without a live Redis. `pub`
/// for the peer test; graph-specs gates only `pub struct/enum/trait/type`, so
/// a `pub fn` needs no spec entry (same rationale as [`default_work_root`]).
pub fn initial_intake_cursor(persisted: Option<String>) -> String {
    persisted.unwrap_or_else(|| "$".to_string())
}

/// Write `agentry:brief:<id>:body <json>` for the given brief.
///
/// The dashboard's `derive_active_briefs` scans `agentry:brief:*:state`
/// and MGETs the matching body keys (see
/// `crates/orchestrator-dashboard/src/routes/views.rs:40-74`), so its
/// render path depends on the body key being present.
/// `redis_io::submit_brief` writes it on the API path; this helper is
/// the daemon-side defensive backfill called from the stream-intake
/// loop so direct-XADD callers (operator tooling, captain scripts,
/// replay/recovery) don't leave the dashboard reading 'No briefs in
/// flight' while the daemon happily processes the brief.
///
/// Idempotent: SET overwrites whatever `submit_brief` wrote with the
/// identical body. The SET error is swallowed and logged at WARN —
/// the body key is render-side, not correctness-side, so a transient
/// Redis hiccup must not abort intake. A serialization failure does
/// propagate (it would indicate a Brief that can't round-trip JSON).
///
/// `pub` so the integration test in
/// `tests/daemon_intake_body_backfill.rs` can drive it directly with
/// a real Redis connection (matches the `compose_meta_verdict`
/// pattern in `tests/daemon_test.rs`).
pub async fn backfill_body_key(conn: &mut ConnectionManager, brief: &Brief) -> Result<()> {
    let body_json = serde_json::to_string(brief)?;
    let body_key = format!("agentry:brief:{}:body", brief.id.0);
    if let Err(e) = conn.set::<_, _, ()>(&body_key, &body_json).await {
        tracing::warn!(brief = %brief.id.0, error = %e, "failed to backfill body key");
    }
    Ok(())
}

/// Acquire a per-project concurrency permit for the given brief.
///
/// Derives the project slug (`brief.project` or `"_global"`), resolves
/// the project's `max_concurrent_briefs` cap via `fetch_project`
/// (falling back to `cfg.max_concurrent_briefs` on `NotFound` or any
/// other lookup error), gets-or-inserts the corresponding semaphore,
/// then awaits a permit. Returns `None` if the semaphore is closed so
/// the caller can `continue` past this brief; on `Some`, returns the
/// owned permit (moved into the spawned task to release on drop).
/// Also logs at INFO if the acquire took more than one second.
pub(crate) async fn acquire_project_permit(
    conn: &mut ConnectionManager,
    cfg: &orchestrator_infra::Config,
    brief: &Brief,
    project_semaphores: &mut HashMap<String, Arc<Semaphore>>,
) -> Option<OwnedSemaphorePermit> {
    let slug = brief.project.as_deref().unwrap_or("_global").to_string();
    let cap: u32 = if let Some(s) = brief.project.as_deref() {
        match redis_io::fetch_project(conn, s).await {
            Ok(p) => p.max_concurrent_briefs.unwrap_or(cfg.max_concurrent_briefs),
            Err(Error::NotFound { .. }) => cfg.max_concurrent_briefs,
            Err(e) => {
                tracing::warn!(brief = %brief.id, error = %e, "fetch_project failed; using global cap");
                cfg.max_concurrent_briefs
            }
        }
    } else {
        cfg.max_concurrent_briefs
    };
    let sem = Arc::clone(
        project_semaphores
            .entry(slug.clone())
            .or_insert_with(|| Arc::new(Semaphore::new(cap as usize))),
    );
    let started = std::time::Instant::now();
    let permit = match sem.acquire_owned().await {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(brief = %brief.id, error = %e, "semaphore closed; skipping brief");
            return None;
        }
    };
    let waited = started.elapsed();
    if waited > std::time::Duration::from_secs(1) {
        tracing::info!(brief = %brief.id, project = %slug, cap = cap, waited_ms = waited.as_millis() as u64, "brief waited for project concurrency slot");
    }
    Some(permit)
}

/// Daemon boot block: workspace init → Redis connect → orphan-branch
/// sweep → agent-state store → projector spawn → daemon-resume scan →
/// wall-clock reaper spawn → optional watchdog spawn → signing key
/// load → verifying key derive → executor wiring → intake cursor read.
///
/// Side-effect order matches the inlined boot block that lived inside
/// `run` before #968 W11A; tracing calls are verbatim. The resolved
/// intake-cursor tracing line stays in `run` because it reads the
/// post-`initial_intake_cursor` value.
///
/// `event_source_factory` and `state_projector_factory` are threaded
/// through to `daemon_resume::resume_orphans`; they are consumed at
/// boot and not captured into the returned context.
///
/// Crate-private so the surface stays internal; in-crate tests can
/// construct the context directly for the future per-phase helpers.
pub(crate) async fn boot(
    cfg: &orchestrator_infra::Config,
    event_source_factory: &Arc<dyn Fn(BriefId) -> Box<dyn EventSource + Send> + Send + Sync>,
    state_projector_factory: &Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>,
    adapters: DaemonAdapters,
) -> Result<DaemonContext> {
    let DaemonAdapters {
        signing_key,
        verifying_key,
        executor,
        reaper_inventory,
        reaper_sink,
        forge_client,
    } = adapters;
    crate::workspace::BriefWorkspace::init(cfg.workspace.workspace_root.clone());

    let mut conn = redis_io::connect(&cfg.redis).await?;
    tracing::info!(url = %cfg.redis.url.rsplit('@').next().unwrap_or("?"), "connected to Redis");

    // Boot-time backfill: sweep orphan auto/* branches left behind by prior
    // shipped briefs (pre-fix daemons did not delete the branch ref on
    // teardown). Failure must not block boot — a stale branch only matters
    // when its id collides with a future dispatch.
    match workspace::sweep_orphan_branches(&BriefWorkspace::root()).await {
        Ok(n) => tracing::info!(swept = n, "boot: orphan auto/* branch sweep complete"),
        Err(e) => tracing::warn!(error = %e, "boot: orphan auto/* branch sweep failed (non-fatal)"),
    }

    let state_path = cfg.state.path.clone();
    let parent = state_path.parent().ok_or_else(|| {
        Error::Config(format!(
            "state path {} has no parent dir",
            state_path.display()
        ))
    })?;
    std::fs::create_dir_all(parent).map_err(|e| Error::Config(format!("create state dir: {e}")))?;
    let state = std::sync::Arc::new(state::open_or_init(&state_path)?);
    tracing::info!(path = %state_path.display(), "agent state store ready");
    // The agent-state projector runs on its OWN dedicated connection so
    // its continuous blocking XREAD does not share the dispatch socket
    // with the main brief loop (connection-ownership invariant, slice D
    // of #748).
    let projector_conn = redis_io::connect(&cfg.redis).await?;
    tokio::spawn(projector::run(Arc::clone(&state), projector_conn));

    // Rail bootstrap MUST land before resume_orphans: resume_orphans re-spawns
    // projector_task for every in-flight Walking brief; on a brand-new Gitea
    // instance receiving its first daemon, a re-attached Walking{ci-watcher}
    // brief would publish "success" status against an UNPROTECTED branch (the
    // protection has not been created yet). Asserting the protection FIRST
    // closes that cold-start window — the in-flight projector's first status
    // POST then lands against a branch whose protection already requires the
    // brief-fsm-shipped context (adversarial-review F1, 2026-05-24).
    if let Err(e) = fsm_merge_status::assert_brief_fsm_shipped_context(&cfg.forge).await {
        tracing::warn!(error = %e, "boot: branch-protection assertion failed; FSM merge rail BLIND");
    }

    // Boot-time orphan scan (#471a): every non-terminal :state whose named
    // container is no longer alive is failed with
    // Reason::DaemonRestartedDuringExecution. A corrupt :state must not
    // prevent boot — log and continue so the daemon comes up.
    match redis_io::connect(&cfg.redis).await {
        Ok(mut resume_conn) => match daemon_resume::resume_orphans(
            &mut resume_conn,
            event_source_factory,
            state_projector_factory,
            Some(Arc::new(cfg.forge.clone())),
        )
        .await
        {
            Ok(report) => tracing::info!(
                scanned = report.scanned,
                failed_dead = report.failed_dead,
                kept_alive = report.kept_alive,
                reattach_failed = report.reattach_failed,
                "boot: daemon resume scan complete",
            ),
            Err(e) => tracing::warn!(error = %e, "boot: daemon resume scan failed (non-fatal)"),
        },
        Err(e) => tracing::warn!(error = %e, "boot: daemon resume connect failed (non-fatal)"),
    }

    // Wall-clock reaper (L.5 of EPIC #246): scans every 30s for briefs
    // stuck in non-terminal state past their `budget.max_wall_seconds`,
    // pushes `BriefEvent::BudgetExhausted` to the trace stream so the
    // per-brief lifecycle FSM transitions to terminal Failed, and
    // best-effort `podman kill`s the orphan containers. Closes the
    // wall-clock-no-Failed orphan class (Cases 2/3/4 in
    // `docs/forensics/orphan_pattern.md`).
    //
    // RFC v4 step 3: the `reaper_inventory` + `reaper_sink` adapters
    // are constructed in `bin/orchestratord.rs` (composition root) and
    // passed in here. The reaper's dedicated Redis connection is opened
    // in the binary so the lib does not construct infra adapters.
    // The dedicated-connection invariant (closes #748) is preserved by
    // the binary's connection allocation; the reaper still runs on a
    // connection that is NOT shared with the dispatch loop's continuous
    // blocking XREAD.
    tokio::spawn(reaper_ports::run(
        reaper_inventory,
        reaper_sink,
        reaper_ports::DEFAULT_WALL_CLOCK_SECONDS,
        std::time::Duration::from_secs(reaper_ports::REAPER_INTERVAL_SECONDS),
    ));
    match std::env::var("MISTRAL_API_KEY") {
        Ok(key) if !key.is_empty() => {
            let watchdog_cfg = crate::watchdog::Watchdog::new_default(&cfg.watchdog, key);
            tokio::spawn(crate::watchdog::run(
                Arc::clone(&state),
                conn.clone(),
                watchdog_cfg,
            ));
        }
        _ => {
            tracing::info!("MISTRAL_API_KEY not set; watchdog dormant - set it in ~/.config/agentry/api-keys.env to enable per-agent diagnostics");
        }
    }

    // RFC v4 step 3: signing key load + verifying key derivation +
    // executor construction all moved to `bin/orchestratord.rs`
    // (composition root). The values are passed in via `boot`'s
    // parameters so the lib never constructs infra adapters and never
    // touches the filesystem for keys.
    // Resolve the intake cursor from Redis so a restart resumes after the
    // last consumed brief, closing the boot/down-window gap where a brief
    // XADDed while the daemon was down (or in its boot window) is silently
    // dropped by a bare unpersisted "$" start (#712). On a transient GET
    // error fall back to "$" (only-new) — never replay. `initial_intake_cursor`
    // owns the absent-or-error -> "$" default so it is unit-testable.
    let initial_cursor: Option<String> = match conn.get(redis_io::STREAM_INTAKE_CURSOR_KEY).await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "intake cursor GET failed; defaulting to \"$\" (only-new, no replay)");
            None
        }
    };

    Ok(DaemonContext {
        conn,
        state,
        signing_key,
        verifying_key,
        executor,
        initial_cursor,
        forge_client,
    })
}
