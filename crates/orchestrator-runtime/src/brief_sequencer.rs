//! Brief-sequencer helpers relocated out of daemon.rs (RFC daemon-marker-promotion Step 7).

use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_types::{
    now as ts_now, Brief, BriefId, DaemonLiveness, LivenessState, PendingRedeploy, ProjectSlug,
    VerdictKind,
};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::daemon::DaemonAdapters;
use crate::dispatch_on_landing;
use crate::intake_validation;
use crate::lifecycle_driver;
use crate::lifecycle_ports::{EventSource, StateProjector, TraceWriter};
use crate::lifecycle_redis::{RedisDolAdapter, RedisTraceWriter};
use crate::orchestration_ports::ForgePort;
use crate::redeploy_preflight;
use crate::redeploy_preflight::InflightBrief;
use crate::workspace;
use crate::{daemon_resume, fsm_merge_status, reaper_ports};
use ed25519_dalek::SigningKey;
use orchestrator_observe::{projector, state};
use orchestrator_types::Executor;

/// Marker type that anchors the `orchestration.md ## BriefSequencer`
/// spec H2 against the daemon's brief-intake loop. The actual loop
/// body lives in [`run`] (this module); the marker exists so
/// graph-specs equivalence can resolve the H2 to a pub item. RFC v4
/// step 8 — the BriefSequencer concept describes the daemon's
/// single-ingress responsibility: own the read-cursor on
/// `agentry:briefs`, sequence intake-validation → permit acquisition
/// → `tokio::spawn`. A future PR may refactor [`run`]'s body into an
/// impl block on this type; today the type is the anchor.
///
/// `#[allow(dead_code)]` is the council-ratified post-review P5c
/// signal that this marker has no production caller by design:
/// the spec at `orchestration.md ## BriefSequencer` documents the
/// transitional anchor pattern, and RFC v4 §4 (anti-dead-artifact)
/// is locally relaxed here under that council ratification (2026-05-24
/// post-review pass, 2-2 split-resolved by Captain on §4-invariant
/// strength). The allow makes the local exception explicit.
#[allow(dead_code)]
pub struct BriefSequencer;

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
    let body_key = brief.id.key_body();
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
    // Silent-state #3 (#1968): `acquire_owned().await` blocks inline when the
    // project is at its concurrency cap, logging only AFTER acquisition. Probe
    // first with the non-blocking `try_acquire_owned`: on the fast path (a free
    // slot) the behavior is near-identical (one extra `Arc::clone` — an atomic
    // refcount bump — no I/O, no await) and no heartbeat is written. Only when
    // the slot is genuinely contended do we go loud — an INFO line and an
    // `AwaitingPermit` heartbeat at entry — so the watcher can attribute the
    // quiet to a concurrency wait rather than a wedge.
    if let Ok(p) = Arc::clone(&sem).try_acquire_owned() {
        return Some(p);
    }
    tracing::info!(
        brief = %brief.id,
        project = %slug,
        cap = cap,
        "brief awaiting project concurrency slot (cap reached)",
    );
    record_liveness(conn, LivenessState::AwaitingPermit, brief.id.0.as_str()).await;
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

/// Boot-time orphan scan: open a dedicated Redis connection and invoke
/// `daemon_resume::resume_orphans`. Every non-terminal `:state` whose named
/// container is no longer alive is failed with
/// `Reason::DaemonRestartedDuringExecution` (#471a). A connect failure or a
/// resume scan error is non-fatal — logged and boot continues so the daemon
/// comes up. Extracted from [`boot`] to stay below the complexity wall.
async fn boot_resume_scan(
    cfg: &orchestrator_infra::Config,
    event_source_factory: &Arc<
        dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync,
    >,
    state_projector_factory: &Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>,
    executor: &Arc<dyn Executor + Send + Sync + 'static>,
) {
    // Rail bootstrap MUST land before resume_orphans (see boot for the ordering
    // rationale); by the time this helper is called, the protection assertion
    // has already been attempted.
    match redis_io::connect(&cfg.redis).await {
        Ok(mut resume_conn) => match daemon_resume::resume_orphans(
            &mut resume_conn,
            event_source_factory,
            state_projector_factory,
            Some(Arc::new(cfg.forge.clone())),
            executor,
        )
        .await
        {
            Ok(report) => tracing::info!(
                scanned = report.scanned,
                failed_dead = report.failed_dead,
                kept_alive = report.kept_alive,
                reattach_failed = report.reattach_failed,
                stranded_failed = report.stranded_failed,
                "boot: daemon resume scan complete",
            ),
            Err(e) => tracing::warn!(error = %e, "boot: daemon resume scan failed (non-fatal)"),
        },
        Err(e) => tracing::warn!(error = %e, "boot: daemon resume connect failed (non-fatal)"),
    }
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
    event_source_factory: &Arc<
        dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync,
    >,
    state_projector_factory: &Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>,
    adapters: DaemonAdapters,
) -> Result<DaemonContext> {
    let DaemonAdapters {
        signing_key,
        executor,
        reaper_inventory,
        reaper_sink,
        forge_port,
        quiescence_inventory,
    } = adapters;
    // Convert Box<dyn ForgePort> → Arc<dyn ForgePort> so the port can be
    // cheaply cloned into each per-brief DispatchContext (same pattern as
    // the `executor` Arc).
    let forge_port: Arc<dyn ForgePort + Send + Sync + 'static> = Arc::from(forge_port);
    crate::workspace::init(cfg.workspace.workspace_root.clone());

    let mut conn = redis_io::connect(&cfg.redis).await?;
    tracing::info!(url = %cfg.redis.url.rsplit('@').next().unwrap_or("?"), "connected to Redis");

    // Boot-time backfill: sweep orphan auto/* branches left behind by prior
    // shipped briefs (pre-fix daemons did not delete the branch ref on
    // teardown). Failure must not block boot — a stale branch only matters
    // when its id collides with a future dispatch.
    //
    // Query open-PR head refs first so the sweep can apply the open-PR guard
    // (INV-brief_workspace-orphan-sweep-open-pr-guard): None → forge query
    // unavailable → fail-safe (defer all deletes this boot).
    let open_pr_heads = fsm_merge_status::open_pr_head_refs(&cfg.forge).await;
    match workspace::sweep_orphan_branches(&workspace::root(), open_pr_heads.as_ref()).await {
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
    boot_resume_scan(
        cfg,
        event_source_factory,
        state_projector_factory,
        &executor,
    )
    .await;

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
        Arc::clone(&executor),
        reaper_ports::DEFAULT_WALL_CLOCK_SECONDS,
        std::time::Duration::from_secs(reaper_ports::REAPER_INTERVAL_SECONDS),
    ));
    // Captain-direct blesser: low-frequency background pass that posts the
    // brief-fsm-shipped context with state "success" for open PRs whose head
    // branch is not auto/* (no brief FSM governs those — they would be
    // permanently blocked otherwise). Daemon is the SOLE publisher; auto/*
    // heads are explicitly excluded so the FSM-transition publication remains
    // the only source of the context for fleet PRs.
    tokio::spawn(fsm_merge_status::run_captain_direct_blesser(
        cfg.forge.clone(),
    ));
    // Shipped-PR merge sweep (#1956 D2): low-frequency background pass that
    // merges open auto/* PRs whose brief reached terminal Shipped state AFTER
    // the ci-watcher leg exited. Complements D1 (the orphan-sweep open-PR
    // guard that stops the orphan sweep from deleting such branches). See
    // specs/concepts/orchestration.md ## BriefSequencer for the full D2 spec.
    tokio::spawn(fsm_merge_status::run_shipped_pr_merge_sweep(
        cfg.forge.clone(),
        cfg.redis.clone(),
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
        executor,
        initial_cursor,
        forge_port,
        quiescence_inventory,
    })
}

/// Owned bundle of inputs handed to [`dispatch_brief`] — every value
/// crosses the `tokio::spawn` boundary by move/clone, so the bundle is
/// owned (no borrowed lifetimes) and the per-brief task gets full
/// ownership of its connection handles, factories, and signing material.
///
/// Lives next to [`dispatch_brief`] because its only constructor is the
/// outer `run` loop and its only consumer is `dispatch_brief`. Fields
/// are `pub(crate)` so the construction site reads as a plain struct
/// literal; in-crate tests can also construct directly.
pub(crate) struct DispatchContext {
    pub(crate) brief: Brief,
    pub(crate) brief_id: BriefId,
    /// Held across the brief's lifetime; the `OwnedSemaphorePermit` is
    /// released when [`dispatch_brief`] returns (per-project concurrency
    /// cap is `Semaphore`-enforced — see #157 Seam 1).
    pub(crate) permit: OwnedSemaphorePermit,
    /// Dedicated Redis connection for `handle_brief` + post-handle
    /// hooks (cloned from the daemon's `conn` so the outer intake-read
    /// loop is not blocked by per-brief redis chatter).
    pub(crate) conn: ConnectionManager,
    /// Separate Redis connection threaded into `projector_task` for the
    /// `agentry:verdicts` writer (so projector + per-brief redis ops can
    /// proceed without contending on a single multiplexed slot).
    pub(crate) conn_for_verdict_emit: ConnectionManager,
    pub(crate) signing: Arc<SigningKey>,
    pub(crate) executor: Arc<dyn Executor + Send + Sync + 'static>,
    pub(crate) cfg: orchestrator_infra::Config,
    pub(crate) event_source_factory:
        Arc<dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync>,
    pub(crate) state_projector_factory:
        Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>,
    /// Forge read-port cloned from the daemon-level `forge_port`; shares the
    /// underlying adapter across all per-brief dispatch tasks.
    pub(crate) forge_port: Arc<dyn ForgePort + Send + Sync + 'static>,
}

/// Await the projector task with a 60-second timeout budget.
///
/// A hung projector cannot block the daemon task; failures and panics are
/// logged. The 60s budget comfortably covers post-`handle_brief` catch-up
/// (observed <1s) while still pinning pathological hangs to a logged timeout.
/// Silent projector failure was the root cause of brief orphaning (#580):
/// no terminal verdict, no state, no log. Extracted from [`dispatch_brief`]
/// to stay below the complexity wall.
async fn await_projector(
    brief_id: &BriefId,
    projector_handle: tokio::task::JoinHandle<Result<()>>,
) {
    // The projector task tails the brief's trace stream;
    // when handle_brief returns, the agents have all done
    // their final XADDs but the projector may still be
    // catching up.
    match tokio::time::timeout(std::time::Duration::from_secs(60), projector_handle).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(e))) => {
            tracing::error!(
                brief = %brief_id,
                error = %e,
                "projector_task returned Err — brief state may be incomplete; FSM/role-chain advance lost (root cause of orphaning per #580)"
            );
        }
        Ok(Err(join_err)) => {
            tracing::error!(
                brief = %brief_id,
                join_error = %join_err,
                "projector_task panicked — brief state may be incomplete; FSM/role-chain advance lost (root cause of orphaning per #580)"
            );
        }
        Err(_) => {
            tracing::warn!(
                brief = %brief_id,
                timeout_secs = 60,
                "projector_task did not return within budget; detaching — brief may orphan if projector was stuck mid-write (root cause of orphaning per #580)"
            );
        }
    }
}

/// Terminal dispatch for a completed brief: emit the intent-indexer chain
/// trigger and call `dol_on_brief_terminal` for both the success and the
/// handler-error paths.
///
/// On `Ok(brief_kind)`: emits the chain trigger, then invokes the DOL
/// terminal hook with the verdict kind. On `Err(e)`: logs the error,
/// synthesises and appends an `AbortRequested` trace event, emits the chain
/// trigger, then invokes the DOL terminal hook with `VerdictKind::Failed`.
/// Extracted from [`dispatch_brief`] to stay below the complexity wall.
async fn handle_dispatch_outcome(
    conn: &mut ConnectionManager,
    brief: &Brief,
    brief_id: &BriefId,
    outcome: Result<VerdictKind>,
) {
    let mut dol_adapter = RedisDolAdapter::new(conn.clone());
    match outcome {
        Ok(brief_kind) => {
            if let Err(e) =
                dispatch_on_landing::emit_intent_indexer_chain_trigger(conn, brief).await
            {
                tracing::warn!(brief = %brief_id, error = %e, "intent-indexer chain trigger emission failed (non-fatal)");
            }
            if let Err(e) = dispatch_on_landing::dol_on_brief_terminal(
                conn,
                brief,
                &brief_kind,
                &mut dol_adapter,
            )
            .await
            {
                tracing::error!(brief = %brief_id, error = %e, "DOL hook failed");
            }
        }
        Err(e) => handle_brief_failure(conn, brief, brief_id, e, &mut dol_adapter).await,
    }
}

/// Error-path arm of [`handle_dispatch_outcome`]: synthesise an
/// `AbortRequested` trace event, emit the intent-indexer chain trigger, and
/// call `dol_on_brief_terminal` with `VerdictKind::Failed`. Extracted to
/// stay below the complexity wall.
async fn handle_brief_failure(
    conn: &mut ConnectionManager,
    brief: &Brief,
    brief_id: &BriefId,
    e: Error,
    dol_adapter: &mut RedisDolAdapter,
) {
    tracing::error!(brief = %brief_id, error = %e, "brief handling failed");
    let abort_event = orchestrator_types::lifecycle::BriefEvent::AbortRequested {
        actor: "daemon".into(),
        message: format!("handler error: {e}"),
    };
    let payload = serde_json::to_value(&abort_event).unwrap_or_else(|_| serde_json::json!({}));
    let event = orchestrator_types::Event::new(orchestrator_types::EventKind::Event { payload });
    let mut writer = RedisTraceWriter::new(conn.clone());
    if let Err(emit_err) = writer.append(brief_id, "daemon", &event).await {
        tracing::warn!(
            brief = %brief_id,
            error = %emit_err,
            "append_trace AbortRequested failed"
        );
    }
    if let Err(e) = dispatch_on_landing::emit_intent_indexer_chain_trigger(conn, brief).await {
        tracing::warn!(brief = %brief_id, error = %e, "intent-indexer chain trigger emission failed (non-fatal)");
    }
    if let Err(e) =
        dispatch_on_landing::dol_on_brief_terminal(conn, brief, &VerdictKind::Failed, dol_adapter)
            .await
    {
        tracing::warn!(brief = %brief_id, error = %e, "daemon: dol_on_brief_terminal failed in brief-handler error path; chain triggers may not fire");
    }
}

/// Per-brief dispatch task body — runs inside the `tokio::spawn` the
/// outer `run` loop fires for every accepted brief. Owns the brief's
/// lifetime from `permit` acquisition through `handle_brief` to the
/// terminal DOL hook.
///
/// Sequence (preserved byte-identically from the inlined block):
/// 1. **Pre-handle setup** — `fetch_team` → `build_walk_config` →
///    `derive_entry_node`. On topology malformation, log + return
///    early (no role spawns, brief stays in intake).
/// 2. **Projector spawn** — construct `event_source` and
///    `state_projector` from the factories, spawn
///    [`crate::lifecycle_driver::projector_task`] (sole writer to
///    `agentry:verdicts`).
/// 3. **Role chain** — call [`handle_brief`]; the spawner / FSM /
///    rework dispatch all live underneath.
/// 4. **Bounded projector await** — [`await_projector`] wraps
///    `tokio::time::timeout(60s, projector_handle)`. A hung projector
///    cannot block the daemon task; failures and panics are logged
///    (the silent-failure-here was the root cause of brief orphaning
///    per #580).
/// 5. **Terminal dispatch** — [`handle_dispatch_outcome`] runs
///    `dol_on_brief_terminal`. On `Err(e)`, synthesize and append an
///    `AbortRequested` trace event, then call `dol_on_brief_terminal`
///    with `VerdictKind::Failed`.
///
/// Loop semantics: no loops in this fn itself — the per-brief lifetime
/// is straight-line. The only branching is the `match outcome { Ok |
/// Err }` terminal-dispatch arm, delegated to [`handle_dispatch_outcome`].
///
/// `pub(crate)` so in-crate tests can construct a [`DispatchContext`]
/// and invoke this fn directly; matches the visibility pattern of the
/// other extracted helpers (`boot`, `setup_brief`, `compute_ready`,
/// `prepare_runs`, `fan_out_runs`, `outcome_processing::process_outcomes`,
/// `rework_dispatch::dispatch_reworks`, `acquire_project_permit`).
///
/// Extracted from `run` (godobj sweep W19 of #968 §1 Phase 6).
#[tracing::instrument(skip_all, fields(brief = %ctx.brief_id))]
pub(crate) async fn dispatch_brief(ctx: DispatchContext) {
    let DispatchContext {
        brief,
        brief_id,
        permit,
        conn,
        conn_for_verdict_emit,
        signing,
        executor,
        cfg,
        event_source_factory,
        state_projector_factory,
        forge_port,
    } = ctx;
    let _permit = permit; // released on drop
    let mut conn_for_brief = conn;

    // Project the team topology into the FSM's
    // per-phase gate config (verifier/reviewer fan-in
    // expected_roles, policy hardcoded AllMustPass for
    // Phase 1). The projector_task threads this through
    // every `handle()` call so Verifying/Reviewing
    // construct with the gate config available;
    // 396b-3 will swap the serial transitions for
    // walk_config: built from team topology, threaded to
    // the FSM projector for every handle() call. entry_node
    // is the unique topology root (verified once per
    // brief); if the topology is malformed the brief
    // fails terminally with Reason::TopologyInvalid
    // before any role spawns.
    let (walk_config, entry_node) = match redis_io::fetch_team(&mut conn_for_brief, &brief.topology)
        .await
    {
        Ok(team) => {
            let wc = lifecycle_driver::build_walk_config(&team);
            match lifecycle_driver::derive_entry_node(&wc) {
                Ok(en) => (Arc::new(wc), Arc::new(en)),
                Err(reason) => {
                    tracing::error!(brief = %brief_id, ?reason, "topology missing unique entry vertex; skipping brief");
                    return;
                }
            }
        }
        Err(e) => {
            tracing::error!(brief = %brief_id, error = %e, "fetch_team failed; skipping brief");
            return;
        }
    };

    // INV-brief_lifecycle-single-walker: acquire the per-brief walker claim
    // before spawning the FSM projector. Refused when another driver (from a
    // duplicate delivery or a race at the sequencer) already holds the claim.
    // On refusal, emit a structured trace event and return without spawning
    // any roles — the live walk is untouched.
    let walker_claim_holder = {
        let holder = format!("sequencer:{}", brief_id.0);
        let mut claim_conn = conn_for_brief.clone();
        match crate::walker_claim::try_acquire(&mut claim_conn, &brief_id, &holder).await {
            Ok(None) => Some(holder),
            Ok(Some(ref current_holder)) => {
                tracing::warn!(
                    brief = %brief_id,
                    current_holder = %current_holder,
                    "dispatch_brief: walker claim held; refusing duplicate walk (INV-brief_lifecycle-single-walker)",
                );
                let mut trace_conn = conn_for_brief.clone();
                crate::walker_claim::emit_refusal_trace_event(
                    &mut trace_conn,
                    &brief_id,
                    "sequencer",
                    current_holder,
                )
                .await;
                return;
            }
            Err(e) => {
                tracing::error!(
                    brief = %brief_id,
                    error = %e,
                    "dispatch_brief: walker claim acquisition failed; skipping brief",
                );
                return;
            }
        }
    };

    // FSM projector: drives the brief lifecycle and is
    // the sole writer to `agentry:verdicts`. The role
    // chain below produces the trace events the
    // projector consumes.
    let event_source = (event_source_factory)(brief_id.clone(), entry_node.0.clone());
    let state_projector = (state_projector_factory)(brief_id.clone());
    let forge_for_status = Some(Arc::new(cfg.forge.clone()));
    let projector_handle = tokio::spawn(lifecycle_driver::projector_task(
        brief_id.clone(),
        event_source,
        state_projector,
        Some(conn_for_verdict_emit),
        walk_config,
        entry_node,
        forge_for_status,
        Some(Box::new(crate::reaper_redis::RedisReaperSink::new(
            conn_for_brief.clone(),
            Arc::clone(&executor),
        ))),
        walker_claim_holder,
    ));

    // RFC v4 step 6 + post-review P8a: the `_reader` parameter that
    // `handle_brief` formerly declared was deleted as a dead-artifact
    // per council 4-0 ratification. `handle_brief` now constructs its
    // own per-call `RedisTraceReader` inline at the two
    // `messages_by_role_from_trace` sites (sequential `&mut self`
    // reborrows in the outer loop are fine without threading).
    let outcome = crate::daemon::handle_brief(
        &mut conn_for_brief,
        &*executor,
        &brief,
        &cfg,
        &signing,
        &*forge_port,
    )
    .await;

    await_projector(&brief_id, projector_handle).await;
    handle_dispatch_outcome(&mut conn_for_brief, &brief, &brief_id, outcome).await;
}

pub(crate) struct DaemonContext {
    /// Dispatch-loop Redis connection. `mut` after destructure so the
    /// XREAD/SET intake calls in `run` can borrow it mutably.
    pub(crate) conn: ConnectionManager,
    /// Agent-state store shared with the projector and watchdog
    /// background tasks; both held `Arc::clone(&state)` before the
    /// extraction.
    pub(crate) state: Arc<state::State>,
    /// Ed25519 signer used to mint work permits.
    pub(crate) signing_key: Arc<SigningKey>,
    /// Podman-backed `Executor` port adapter built once and reused for
    /// every brief.
    pub(crate) executor: Arc<dyn Executor + Send + Sync + 'static>,
    /// Persisted intake cursor read from Redis at boot. `None` on
    /// first-ever boot or on a transient GET error; the `Option` is
    /// resolved to a stream id by [`initial_intake_cursor`] in `run`.
    pub(crate) initial_cursor: Option<String>,
    /// Forge read-port; `Arc` so it can be cheaply cloned into each
    /// per-brief [`DispatchContext`] (same pattern as `executor`).
    pub(crate) forge_port: Arc<dyn ForgePort + Send + Sync + 'static>,
    /// Inventory adapter for the pending-redeploy quiescence scan.
    /// Moved from `DaemonAdapters`; polled each tick the hold is active.
    pub(crate) quiescence_inventory: Box<dyn reaper_ports::BriefInventory + Send + Sync + 'static>,
}

/// Daemon-level context threaded into [`process_next_brief`] — groups the
/// six loop-invariant handles so the function signature stays well under the
/// argument limit.
struct IntakeDriverCtx<'a> {
    cfg: &'a orchestrator_infra::Config,
    signing_key: &'a Arc<SigningKey>,
    executor: &'a Arc<dyn Executor + Send + Sync + 'static>,
    event_source_factory:
        &'a Arc<dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync>,
    state_projector_factory:
        &'a Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>,
    forge_port: &'a Arc<dyn ForgePort + Send + Sync + 'static>,
}

/// Intake one brief from the XREAD stream: update the cursor, persist it,
/// log the receipt, run the contract-presence check, validate intake, backfill
/// the body key, acquire a project permit, then spawn [`dispatch_brief`].
///
/// Returns `Ok(())` in all non-fatal cases — a `Rejected` intake outcome or
/// a failed permit acquisition are silent early returns, not errors. Only
/// Redis infra errors propagate via `?` so the outer `run` loop can back off.
/// Extracted from [`run`] to stay below the complexity wall.
/// Per-project topology-apply admission hold: if the brief names a project with
/// a `PendingTopologyApply` marker set, park the brief on that project's parked
/// list and return `true` (the caller returns early — the intake cursor has
/// already advanced, so the parked list is what preserves the brief for drain on
/// hold release). Returns `false` to admit normally.
///
/// Unlike the fleet-wide `poll_redeploy_hold` (which stops consuming the stream
/// entirely), this is per-brief so other projects keep flowing. Fail-open: a
/// marker-read or park-write error logs and returns `false` (admit) — a redis
/// blip must never wedge intake. See `orchestration.md ## BriefSequencer`.
///
/// `pub` so the peer `tests/` crate can drive it against a live test-redis
/// (mirrors the `apply_quiescence_notify` visibility for `sequencer_hold`).
pub async fn park_if_topology_held(conn: &mut ConnectionManager, brief: &Brief) -> bool {
    let Some(project) = brief.project.as_deref() else {
        return false;
    };
    let slug = ProjectSlug(project.to_string());
    match redis_io::read_pending_topology_apply(conn, &slug).await {
        Ok(Some(_marker)) => match redis_io::push_topology_parked(conn, &slug, brief).await {
            Ok(()) => {
                tracing::info!(
                    brief = %brief.id,
                    project = %project,
                    "topology-apply hold: brief parked (project intake held)",
                );
                true
            }
            Err(e) => {
                tracing::warn!(brief = %brief.id, project = %project, error = %e, "topology-apply hold: park failed; admitting brief");
                false
            }
        },
        Ok(None) => false,
        Err(e) => {
            tracing::warn!(brief = %brief.id, project = %project, error = %e, "topology-apply hold check failed; admitting brief");
            false
        }
    }
}

/// Drain a project's topology-apply parked list back into intake: re-submit
/// each parked brief to `agentry:briefs` in FIFO order, then clear the list.
/// Returns the number of briefs re-admitted.
///
/// Called by `captain quiesce release` AFTER the `PendingTopologyApply` marker
/// is cleared — otherwise [`park_if_topology_held`] would immediately re-park
/// the re-admitted briefs. Idempotent: an empty list re-admits nothing and
/// returns 0. `pub` so the peer `tests/` crate can drive it against test-redis.
/// See `orchestration.md ## PendingTopologyApply`.
pub async fn drain_topology_parked(
    conn: &mut ConnectionManager,
    project: &ProjectSlug,
) -> Result<usize> {
    let parked = redis_io::read_topology_parked(conn, project).await?;
    let count = parked.len();
    for brief in &parked {
        redis_io::submit_brief(conn, brief).await?;
    }
    redis_io::clear_topology_parked(conn, project).await?;
    Ok(count)
}

async fn process_next_brief(
    sid: String,
    mut brief: Brief,
    last_id: &mut String,
    conn: &mut ConnectionManager,
    ctx: &IntakeDriverCtx<'_>,
    project_semaphores: &mut HashMap<String, Arc<Semaphore>>,
) -> Result<()> {
    *last_id = sid;
    // Persist the intake cursor so the next restart resumes after
    // this brief instead of from "$" (#712). Best-effort: a SET
    // failure is logged but never drops the brief — it only risks
    // re-reading this one id on a restart before the next
    // successful persist.
    let cursor_set: redis::RedisResult<()> = conn
        .set(redis_io::STREAM_INTAKE_CURSOR_KEY, last_id.as_str())
        .await;
    if let Err(e) = cursor_set {
        tracing::warn!(brief = %brief.id, cursor = %last_id, error = %e, "intake cursor SET failed (non-fatal)");
    }
    // Per-project topology-apply hold: park (don't admit) this brief if its
    // project is held. The cursor has already advanced, so the parked list is
    // what preserves the brief; it drains back on hold release. Other projects'
    // briefs are unaffected — only this project's intake is held.
    if park_if_topology_held(conn, &brief).await {
        return Ok(());
    }
    tracing::info!(
        brief = %brief.id,
        kind = ?brief.kind,
        contract_present = brief.contract.is_some(),
        assertion_count = brief.contract.as_ref().map(|c| c.assertions.len()).unwrap_or(0),
        requires_contract = brief.kind.map(|k| k.requires_contract()).unwrap_or(false),
        "received brief",
    );
    if brief.kind.map(|k| k.requires_contract()).unwrap_or(false) && brief.contract.is_none() {
        tracing::warn!(
            brief = %brief.id,
            kind = ?brief.kind,
            "non-trivial brief kind missing contract — log-only observation; future slice (B6) will reject at intake",
        );
    }
    // Intake gate chain — gates 1-6 are now run end-to-end
    // by `intake_validation::validate_intake_full` (RFC v4
    // step 8). Gates 1-5 were extracted in #968 §1 Phase 3
    // / W12A; gate-6 anchor-validation was relocated from
    // this body in RFC v4 step 8 so the intake-validation
    // bounded context owns the full chain.
    //
    // The helper short-circuits on the first failure,
    // emitting the appropriate intake-reject side-effects
    // (verdict + trace event + terminal :state record)
    // before returning `Rejected`. Infra errors propagate
    // via `?` and surface at the daemon's outer XREAD
    // loop.
    // Per #1041: validate_intake_full now takes &mut dyn
    // IntakePort instead of &mut ConnectionManager —
    // construct the production adapter per iteration with
    // an arc-cheap connection clone (CP-8 pattern).
    let mut intake_port = intake_validation::RedisIntakeAdapter::new(conn.clone());
    match intake_validation::validate_intake_full(&mut intake_port, ctx.cfg, &brief).await? {
        intake_validation::IntakeOutcome::Rejected => return Ok(()),
        intake_validation::IntakeOutcome::Accept => {
            // INV-mission-rejection-feedback: an accepted child dispatch for
            // this objective resets the consecutive rejection run best-effort.
            // No-op for non-mission briefs (no payload.issue_number).
            intake_validation::reset_objective_rejection_run(conn, &brief).await;
        }
    }
    // Post-Accept: `validate_intake_full.Accept` is the
    // contractual guarantee that the brief is dispatchable
    // (gates 1-6 passed including target_repo extraction
    // and anchor validation). RFC v4 step 8 removed the
    // inline gate-6 block + the explicit `target_repo`
    // re-extraction; downstream code (`dispatch_brief`,
    // `handle_brief`) calls `brief.target_repo()` itself
    // when needed.

    // Budget-size resolution: convert brief.budget.size → max_wall_seconds
    // via the const table so every downstream consumer (reaper, permit
    // broker, dashboard) only reads max_wall_seconds. No-op when size is
    // absent — the reaper's own DEFAULT_WALL_CLOCK_SECONDS fallback applies
    // unchanged. Runs BEFORE backfill_body_key so the resolved body is what
    // the reaper reads from the :body key.
    intake_validation::resolve_budget_size(&mut brief);

    // Defensive backfill of agentry:brief:<id>:body so the
    // dashboard's FSM-derived render path (`derive_active_briefs`
    // scans `agentry:brief:*:state` + MGETs body keys, see
    // crates/orchestrator-dashboard/src/routes/views.rs:40-74)
    // doesn't depend on intake going through `submit_brief`
    // (raw XADD, operator tooling, replay/recovery all bypass it).
    // Idempotent overwrite of submit_brief's pre-write.
    if let Err(e) = backfill_body_key(conn, &brief).await {
        tracing::warn!(brief = %brief.id, error = %e, "body key backfill failed");
    }
    let brief_id = brief.id.clone();
    let Some(permit) = acquire_project_permit(conn, ctx.cfg, &brief, project_semaphores).await
    else {
        return Ok(());
    };
    tokio::spawn(dispatch_brief(DispatchContext {
        brief,
        brief_id,
        permit,
        conn: conn.clone(),
        conn_for_verdict_emit: conn.clone(),
        signing: Arc::clone(ctx.signing_key),
        executor: Arc::clone(ctx.executor),
        cfg: ctx.cfg.clone(),
        event_source_factory: Arc::clone(ctx.event_source_factory),
        state_projector_factory: Arc::clone(ctx.state_projector_factory),
        forge_port: Arc::clone(ctx.forge_port),
    }));
    Ok(())
}

/// Pure quiescence-notify decision: given the current in-flight list, apply
/// the edge-triggered notification to `marker` when the fleet is quiescent
/// and no notification has been sent yet.
///
/// Returns `true` if the notification was emitted this call (caller must
/// persist the updated marker); `false` if already notified or fleet is
/// not quiescent. The `quiesced_at` field on `marker` is the restart-safe
/// dedup key: once persisted, it prevents re-emission after a daemon
/// restart without an additional redis round-trip per poll tick.
///
/// `pub` so the peer `tests/` crate can drive this logic without Redis.
pub fn apply_quiescence_notify(marker: &mut PendingRedeploy, inflight: &[InflightBrief]) -> bool {
    if marker.quiesced_at.is_some() || !inflight.is_empty() {
        return false;
    }
    tracing::info!(
        merged_base_sha = %marker.merged_base_sha,
        redeploy_targets = ?marker.targets,
        "pending-redeploy: fleet quiescent — operator should run `just redeploy`",
    );
    marker.quiesced_at = Some(ts_now());
    true
}

/// Check for a pending-redeploy admission hold and emit the quiescence
/// notification when appropriate.
///
/// Returns `Ok(true)` when a hold is active (caller skips XREAD for this
/// iteration and sleeps); `Ok(false)` when no marker is set (normal intake).
///
/// All I/O uses `conn` with non-blocking commands (GET, SCAN) — no blocking
/// XREAD — preserving the connection-ownership invariant from
/// `orchestration.md ## BriefSequencer ### Connection-ownership`.
///
/// Quiescence scan errors are swallowed and logged (treating an unknown
/// fleet state as "not yet quiescent" is safe: it delays the notification
/// but never loses it). Marker-read errors propagate so the outer loop can
/// log them and continue with intake rather than crashing.
async fn poll_redeploy_hold(
    conn: &mut ConnectionManager,
    inventory: &mut dyn reaper_ports::BriefInventory,
) -> Result<bool> {
    let Some(mut marker) = redis_io::read_pending_redeploy(conn).await? else {
        return Ok(false);
    };
    // Fast path: notification already persisted on a prior tick or run.
    // Skip the scan — hold is still active, just no new work to do.
    if marker.quiesced_at.is_some() {
        return Ok(true);
    }
    let now = ts_now();
    let inflight = match redeploy_preflight::scan_inflight(
        inventory,
        now,
        reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS,
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(
                error = %e,
                "pending-redeploy: quiescence scan failed; treating as not quiescent",
            );
            return Ok(true);
        }
    };
    if apply_quiescence_notify(&mut marker, &inflight) {
        if let Err(e) = redis_io::write_pending_redeploy(conn, &marker).await {
            tracing::warn!(
                error = %e,
                "pending-redeploy: quiescence notify persist failed (non-fatal)",
            );
        }
    }
    Ok(true)
}

/// Best-effort daemon-liveness heartbeat write (#1968).
///
/// Writes a [`DaemonLiveness`] record stamped `now` at the well-known key so a
/// watcher can distinguish a healthy *idle* daemon from a *wedged* one without
/// polling log mtime (the false-positive source that killed two healthy daemons
/// on 2026-06-12). The write is best-effort by contract: a redis error is
/// logged at debug and swallowed — the heartbeat observes the loop, it must
/// never be a new way for the loop to die.
async fn record_liveness(conn: &mut ConnectionManager, state: LivenessState, cursor: &str) {
    let liveness = DaemonLiveness::new(state, cursor, ts_now());
    if let Err(e) = redis_io::write_daemon_liveness(conn, &liveness).await {
        tracing::debug!(error = %e, state = state.tag(), "daemon-liveness heartbeat write failed (non-fatal)");
    }
}

/// Run the daemon loop forever using the given `Config`.
///
/// `event_source_factory` and `state_projector_factory` are invoked
/// once per dispatched brief; the resulting [`EventSource`] and
/// [`StateProjector`] are handed to a per-brief
/// `lifecycle_driver::projector_task` that runs in parallel with the
/// existing orchestrator role-chain (see L.3a / EPIC #246). Production
/// callers wire the Redis adapters from `crate::lifecycle`; tests can
/// inject in-memory adapters.
///
/// [`EventSource`]: crate::lifecycle_ports::EventSource
/// [`StateProjector`]: crate::lifecycle_ports::StateProjector
pub async fn run(
    cfg: &orchestrator_infra::Config,
    event_source_factory: Arc<dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync>,
    state_projector_factory: Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>,
    adapters: DaemonAdapters,
) -> Result<()> {
    let DaemonContext {
        mut conn,
        state: _state, // shared agent-state store consumed by background tasks; run() doesn't touch it
        signing_key,
        executor,
        initial_cursor,
        forge_port,
        mut quiescence_inventory,
    } = boot(
        cfg,
        &event_source_factory,
        &state_projector_factory,
        adapters,
    )
    .await?;
    let mut last_id = initial_intake_cursor(initial_cursor);
    tracing::info!(cursor = %last_id, "intake loop starting from cursor");
    let mut project_semaphores: HashMap<String, Arc<Semaphore>> = HashMap::new();
    let intake_ctx = IntakeDriverCtx {
        cfg,
        signing_key: &signing_key,
        executor: &executor,
        event_source_factory: &event_source_factory,
        state_projector_factory: &state_projector_factory,
        forge_port: &forge_port,
    };

    // The intake loop's blocking `XREAD BLOCK 5000` runs on its OWN dedicated
    // connection — mirroring the projector (boot) and the reaper, per
    // monitoring.md's connection-ownership invariant. Sharing it with the
    // dispatch `conn` (cloned into every `handle_brief`) serialized each
    // per-step dispatch read behind the 5s block — the 2026-05-29 ~5s/step
    // latency. `IntakeConn`'s type makes the shared `conn` impossible to pass.
    let mut intake_conn = redis_io::IntakeConn::connect(&cfg.redis).await?;

    loop {
        // Pending-redeploy admission hold: when a marker is set, stop consuming
        // the intake stream so in-flight briefs can drain to quiescence. The
        // persisted `last_id` cursor is never advanced inside this branch, so
        // admission resumes in-order from the last processed brief once the
        // marker clears (captain cancel or post-redeploy clear).
        match poll_redeploy_hold(&mut conn, quiescence_inventory.as_mut()).await {
            Ok(true) => {
                // Silent-state #1: the admission hold is active. Heartbeat so a
                // watcher sees the daemon is alive-but-paused, not wedged
                // (#1968 — the hold fast path is otherwise mute forever after
                // the first quiescence line, including across restarts).
                record_liveness(&mut conn, LivenessState::RedeployHold, &last_id).await;
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                continue;
            }
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "pending-redeploy hold check failed; proceeding with intake",
                );
            }
        }
        match redis_io::read_next_brief(&mut intake_conn, &last_id, 5_000).await {
            Ok(Some((sid, brief))) => {
                record_liveness(&mut conn, LivenessState::Dispatching, &sid).await;
                process_next_brief(
                    sid,
                    brief,
                    &mut last_id,
                    &mut conn,
                    &intake_ctx,
                    &mut project_semaphores,
                )
                .await?;
            }
            Ok(None) => {
                // Silent-state #2: blocking XREAD timed out with no entries —
                // the idle daemon. Heartbeat so the watcher distinguishes this
                // (the dominant healthy-quiet shape) from a wedge (#1968).
                record_liveness(&mut conn, LivenessState::Idle, &last_id).await;
            }
            Err(e) => {
                tracing::error!(error = %e, "XREAD failed; backing off");
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    }
}
