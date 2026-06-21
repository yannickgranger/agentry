//! Boot-time orphan scan: walks every non-terminal `agentry:brief:*:state`
//! key and either reattaches to its still-running container by re-spawning
//! the per-brief lifecycle driver task, or marks the brief
//! `Failed { DaemonRestartedDuringExecution }` when the named container is
//! gone. Closes the operational hole where any `orchestratord` restart
//! either silently orphaned every in-flight brief (#471) or — post-471a
//! but pre-471b — killed every alive in-flight brief on every redeploy.
//!
//! 471a delivered the conservative fail-only path. 471b adds the reattach
//! happy path: when the agent container is still alive, the daemon
//! re-spawns `lifecycle_driver::projector_task` for the brief and lets
//! the projector resume reading from the brief's trace stream cursor.

use crate::lifecycle_driver;
use crate::lifecycle_ports::{EventSource, StateProjector};
use execution_podman::spawner::container_name;
use orchestrator_infra::redis_io;
use orchestrator_infra::{Error, Result};
use orchestrator_types::brief::brief_state_scan_pattern;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::Executor;
use orchestrator_types::RunData;
use orchestrator_types::{now, Brief, BriefId};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::sync::Arc;

/// Counts emitted at the end of one [`resume_orphans`] sweep.
///
/// `kept_alive` is the count of briefs whose container was alive at scan
/// time AND whose lifecycle driver was successfully re-spawned. A brief
/// whose container was alive but whose reattach setup failed (body
/// missing, team lookup failed, etc.) lands in `reattach_failed` instead
/// — its `:state` is rewritten to `Failed { DaemonRestartedDuringExecution }`
/// just like a dead-container brief, but the operator-visible counter is
/// distinct so a half-live recovery is not conflated with a clean
/// dead-on-arrival case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResumeReport {
    /// Total non-terminal `:state` records the scan inspected (terminal
    /// records are filtered before counting).
    pub scanned: usize,
    /// Records transitioned to `Failed { DaemonRestartedDuringExecution }`
    /// because the named container was not alive.
    pub failed_dead: usize,
    /// Records whose container was alive and whose lifecycle driver was
    /// successfully re-spawned (the projector resumes reading from the
    /// brief's trace stream cursor).
    pub kept_alive: usize,
    /// Count of briefs whose container was alive at scan time but
    /// reattach failed (e.g., body deserialization, team lookup). These
    /// briefs are marked `Failed { DaemonRestartedDuringExecution }` and
    /// their containers are NOT killed (operator may want to inspect).
    pub reattach_failed: usize,
    /// Stranded-claim briefs failed by the second pass (#1965): a
    /// `:body` + `:walker_claim` with NO `:state` means the brief was
    /// consumed from the intake stream (cursor already persisted past
    /// its entry — "never replay") but the daemon died before its
    /// `:state` was minted. No future intake will ever admit it; the
    /// sweep writes a terminal `Failed` so the loss is loud (a real
    /// dashboard verdict, not a silent ⚠ ORPHANED limbo the reaper
    /// later GCs) and the captain re-dispatches a fresh version
    /// deliberately.
    pub stranded_failed: usize,
}

/// Walk every `agentry:brief:*:state` key. For each non-terminal record,
/// either reattach (live container, projector_task spawned) or mark the
/// brief `Failed { DaemonRestartedDuringExecution }` (dead container or
/// reattach setup failure). Returns the per-bucket counts as a
/// [`ResumeReport`].
///
/// The function never panics. Per-record failures (deserialize errors,
/// SET/XADD failures) are logged at WARN and the scan continues; only a
/// SCAN-cursor backend error short-circuits with `Err`.
pub async fn resume_orphans(
    conn: &mut ConnectionManager,
    event_source_factory: &Arc<
        dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync,
    >,
    state_projector_factory: &Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>,
    forge: Option<Arc<orchestrator_infra::config::ForgeConfig>>,
    executor: &Arc<dyn Executor + Send + Sync + 'static>,
) -> Result<ResumeReport> {
    tracing::info!("resume scan begun");

    let keys = scan_state_keys(conn).await?;

    let mut report = ResumeReport {
        scanned: 0,
        failed_dead: 0,
        kept_alive: 0,
        reattach_failed: 0,
        stranded_failed: 0,
    };

    let deps = ReattachDeps {
        event_source_factory,
        state_projector_factory,
        forge,
        executor,
    };

    for key in keys {
        let Some(record) = load_non_terminal_record(conn, &key).await else {
            continue;
        };

        report.scanned += 1;

        let brief_id = record.brief_id.clone();
        let agent_id = brief_state_agent_id(&record.state);

        if should_reattach(executor, &brief_id, &record.state).await {
            let outcome = try_reattach_brief(&brief_id, &agent_id, &record, conn, &deps).await;
            match outcome {
                ReattachOutcome::KeptAlive => report.kept_alive += 1,
                ReattachOutcome::ReattachFailed => report.reattach_failed += 1,
                ReattachOutcome::MarkFailedDropped => {}
            }
            continue;
        }

        if mark_failed(conn, &record).await {
            report.failed_dead += 1;
        }
    }

    report.stranded_failed = fail_stranded_claims(conn).await;

    tracing::info!(
        scanned = report.scanned,
        failed_dead = report.failed_dead,
        kept_alive = report.kept_alive,
        reattach_failed = report.reattach_failed,
        stranded_failed = report.stranded_failed,
        "resume scan complete",
    );

    Ok(report)
}

/// Second resume pass (#1965): fail stranded-claim briefs loudly.
///
/// A brief with a `:body` AND a `:walker_claim` but NO `:state` was
/// consumed from the intake stream (the claim is written at dispatch,
/// and the persisted intake cursor is already past its entry — "never
/// replay") and then lost when the daemon died before its `:state` was
/// minted. No future intake will ever admit it. Each such brief gets a
/// terminal `Failed { DaemonRestartedDuringExecution }` via
/// [`mark_failed`] so the loss surfaces as a real verdict instead of a
/// silent ⚠ ORPHANED limbo the no-state reaper later GCs — the
/// 2026-06-12 five-brief destruction chain.
///
/// Bodies WITHOUT a walker_claim are left alone: they are either queued
/// ahead of the cursor (intake will consume them normally) or pre-claim
/// residue, which stays the reaper GC's property.
///
/// Per-brief failures are logged and skipped; a SCAN failure returns 0
/// (boot must not be blocked by the sweep).
async fn fail_stranded_claims(conn: &mut ConnectionManager) -> usize {
    let body_keys = match orchestrator_infra::redis_io::scan_match(
        conn,
        orchestrator_types::brief::brief_body_scan_pattern(),
        100,
    )
    .await
    {
        Ok(keys) => keys,
        Err(e) => {
            tracing::warn!(error = %e, "resume: stranded-claim body scan failed, skipping pass");
            return 0;
        }
    };
    let mut failed = 0usize;
    for key in body_keys.iter().filter(|k| k.ends_with(":body")) {
        let Some(brief_id) = BriefId::from_body_key(key) else {
            continue;
        };
        if !is_stranded_claim(conn, &brief_id).await {
            continue;
        }
        tracing::warn!(
            brief = %brief_id.0,
            "resume: stranded claim — consumed from intake but no :state minted before \
             daemon death; cursor is past its entry, marking Failed (#1965)"
        );
        let record = BriefStateRecord {
            brief_id,
            // Identity carrier only — mark_failed reads brief_id /
            // parent / composition and writes its own Failed state.
            state: BriefState::Failed {
                reason: Reason::DaemonRestartedDuringExecution,
            },
            parent_brief_id: None,
            composition_role: None,
            at: now(),
        };
        if mark_failed(conn, &record).await {
            failed += 1;
        }
    }
    failed
}

/// True iff the brief is a stranded claim: `:walker_claim` exists and
/// `:state` does NOT. Read errors are logged and answer `false` — the
/// sweep must never fail a brief whose state it could not actually read.
async fn is_stranded_claim(conn: &mut ConnectionManager, brief_id: &BriefId) -> bool {
    let state_exists: bool = match conn.exists(brief_id.key_state()).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(brief = %brief_id.0, error = %e, "resume: stranded-claim :state EXISTS failed, skipping");
            return false;
        }
    };
    if state_exists {
        return false;
    }
    match conn.exists(brief_id.key_walker_claim()).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(brief = %brief_id.0, error = %e, "resume: stranded-claim :walker_claim EXISTS failed, skipping");
            false
        }
    }
}

/// Load a brief's `:state` record and skip-filter it for the resume scan.
///
/// Returns `None` (caller should `continue`) when:
///  - GET fails (logged at WARN),
///  - the key is absent,
///  - the JSON is malformed (logged at WARN), or
///  - the state is terminal (`Shipped` / `Failed`) — silently skipped to
///    avoid duplicate state_log entries.
///
/// Returns `Some(record)` only for non-terminal records the caller must
/// process. Semantics are byte-identical to the inline pre-extraction
/// block (same log strings, same skip order).
async fn load_non_terminal_record(
    conn: &mut ConnectionManager,
    key: &str,
) -> Option<BriefStateRecord> {
    let raw: Option<String> = match conn.get(key).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(key = %key, error = %e, "resume: GET failed, skipping");
            return None;
        }
    };
    let raw = raw?;
    let record: BriefStateRecord = match serde_json::from_str(&raw) {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(key = %key, error = %e, "resume: malformed state record, skipping");
            return None;
        }
    };

    // Terminal records are skipped silently — never re-write or
    // duplicate state_log entries for already-Shipped/Failed briefs.
    if matches!(
        record.state,
        BriefState::Shipped | BriefState::Failed { .. }
    ) {
        return None;
    }
    Some(record)
}

/// Decide whether to attempt a reattach for a non-terminal brief state.
///
/// Post-#495-beta-b: all non-terminal states are `Walking`. The reattach
/// decision keys off `run_data`:
///
///  - `Coder { agent_id }` — probe `container_alive(agent_id)`; reattach
///    iff the container is still up.
///  - `OperatorDecision { .. }` — always reattach (operator-gated
///    parking; container is dead by design, FSM driver consumes
///    `CaptainAccepted` / `CaptainRejected` events from the operator's
///    `captain decide` invocation). Pinned fix for v4 reviewer-claude
///    blocker B8.
///  - `PrTracking { .. }` — always reattach (the ci-watcher node is
///    daemon-poll-driven, not container-bound after the initial spawn).
///  - `None` / `Extension { .. }` — always reattach (the node's class
///    is operator_gated / poll-driven; not container-bound).
///
/// Any non-`Walking` state returns `false` (defensive; non-terminal
/// records are expected to be `Walking` post-#495-beta-b).
async fn should_reattach(
    executor: &Arc<dyn Executor + Send + Sync + 'static>,
    brief_id: &BriefId,
    state: &BriefState,
) -> bool {
    match state {
        BriefState::Walking { run_data, .. } => match run_data {
            RunData::Coder { agent_id } => container_alive(executor, brief_id, agent_id).await,
            RunData::OperatorDecision { .. } => true,
            RunData::PrTracking { .. } => true,
            RunData::None | RunData::Extension { .. } => true,
        },
        _ => false,
    }
}

/// Per-record reattach outcome — the counter the caller should bump.
///
/// `MarkFailedDropped` is the case where reattach failed AND the
/// subsequent `mark_failed` SET also failed — caller bumps nothing,
/// matching pre-refactor behaviour where a failed `mark_failed` left
/// every counter untouched for that record.
enum ReattachOutcome {
    KeptAlive,
    ReattachFailed,
    MarkFailedDropped,
}

/// The reattach dependencies threaded unchanged from [`resume_orphans`] down
/// through [`try_reattach_brief`] into [`reattach_brief`]: the lifecycle-driver
/// factories, the optional forge config, and the execution port. Bundled so the
/// per-record helpers stay within argument budget; borrowed for one scan, with
/// `forge` cloned per spawned projector.
struct ReattachDeps<'a> {
    event_source_factory:
        &'a Arc<dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync>,
    state_projector_factory:
        &'a Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>,
    forge: Option<Arc<orchestrator_infra::config::ForgeConfig>>,
    executor: &'a Arc<dyn Executor + Send + Sync + 'static>,
}

/// Attempt to reattach a brief. On success bump `kept_alive`; on failure
/// log and best-effort `mark_failed`, bumping `reattach_failed` only if
/// the mark landed. Extracted from `resume_orphans` to keep the outer
/// loop body within cognitive budget — semantics are byte-identical.
async fn try_reattach_brief(
    brief_id: &BriefId,
    agent_id: &Option<&str>,
    record: &BriefStateRecord,
    conn: &mut ConnectionManager,
    deps: &ReattachDeps<'_>,
) -> ReattachOutcome {
    match reattach_brief(brief_id, conn, deps).await {
        Ok(()) => {
            tracing::info!(
                brief = %brief_id.0,
                agent = ?agent_id,
                state = ?record.state,
                "resume: reattached lifecycle driver",
            );
            ReattachOutcome::KeptAlive
        }
        Err(e) => {
            tracing::warn!(
                brief = %brief_id.0,
                agent = ?agent_id,
                error = %e,
                "resume: reattach failed; falling through to mark Failed",
            );
            if mark_failed(conn, record).await {
                ReattachOutcome::ReattachFailed
            } else {
                ReattachOutcome::MarkFailedDropped
            }
        }
    }
}

/// Re-spawn the per-brief `lifecycle_driver::projector_task` for a brief
/// whose container is still alive on boot. Constructs the same
/// `EventSource` / `StateProjector` shape the original dispatch used and
/// hands them to `projector_task`; the projector resumes from the trace
/// stream cursor and observes any subsequent terminal event the
/// container produces.
///
/// **Limitation (v0 reattach).** This brief (471b) does NOT reattach the
/// role-chain side of the original dispatch (`handle_brief`'s
/// outbox-watching loop). The role chain's in-process state — polling
/// cursors, in-memory retry budgets, semaphores — is gone at restart,
/// and faithfully resurrecting it is out of scope here. The agent
/// container itself keeps producing trace events that the new projector
/// consumes: if the container completes normally the projector observes
/// the terminal event and writes the verdict via the existing
/// terminal-emit code path; if the container produces an error event
/// the FSM transitions to `Failed` via the existing universal handler.
/// The single observable loss is the role chain's ability to dispatch
/// the NEXT role in the chain (e.g., spawn the reviewer after the
/// coder ships) — post-reattach briefs DO complete the in-flight role's
/// work but do NOT auto-progress to the next role. A v2 reattach can
/// re-spawn the role chain via a follow-up brief; for v0 this is the
/// acceptable cost for not losing all in-flight work on every redeploy.
#[tracing::instrument(skip_all, fields(brief = %brief_id.0))]
async fn reattach_brief(
    brief_id: &BriefId,
    conn: &mut ConnectionManager,
    deps: &ReattachDeps<'_>,
) -> Result<()> {
    let body_key = brief_id.key_body();
    let raw: Option<String> = conn
        .get(&body_key)
        .await
        .map_err(|e| Error::Config(format!("reattach: GET {body_key}: {e}")))?;
    let raw = raw.ok_or_else(|| {
        Error::Config(format!(
            "reattach: missing brief body at {body_key}; cannot resolve topology"
        ))
    })?;
    let brief: Brief = serde_json::from_str(&raw)
        .map_err(|e| Error::Config(format!("reattach: deserialize brief body: {e}")))?;

    let team = redis_io::fetch_team(conn, &brief.topology)
        .await
        .map_err(|e| Error::Config(format!("reattach: fetch_team: {e}")))?;
    let walk_config = lifecycle_driver::build_walk_config(&team);
    let entry_node = lifecycle_driver::derive_entry_node(&walk_config).map_err(|reason| {
        Error::Config(format!(
            "reattach: topology has no unique entry vertex: {reason:?}"
        ))
    })?;
    let walk_config = Arc::new(walk_config);
    let entry_node = Arc::new(entry_node);

    // INV-brief_lifecycle-single-walker: force-acquire the walker claim before
    // re-spawning the projector. The daemon has just restarted, so the previous
    // holder is definitively dead; force_acquire overwrites any stale claim.
    let holder = format!("resume:{}", brief_id.0);
    if let Err(e) = crate::walker_claim::force_acquire(conn, brief_id, &holder).await {
        return Err(Error::Config(format!(
            "reattach: walker claim force-acquire failed: {e}"
        )));
    }

    let event_source = (deps.event_source_factory)(brief_id.clone(), entry_node.0.clone());
    let state_projector = (deps.state_projector_factory)(brief_id.clone());
    let verdict_conn = conn.clone();

    tokio::spawn(lifecycle_driver::projector_task(
        brief_id.clone(),
        event_source,
        state_projector,
        Some(verdict_conn),
        walk_config,
        entry_node,
        deps.forge.clone(),
        Some(Box::new(crate::reaper_redis::RedisReaperSink::new(
            conn.clone(),
            Arc::clone(deps.executor),
        ))),
        Some(holder),
    ));

    Ok(())
}

/// Write `Failed { DaemonRestartedDuringExecution }` for the given
/// non-terminal record. Returns `true` if the SET landed (the XADD to
/// `:state_log` is best-effort — its failure is logged but does not
/// flip the return value, mirroring 471a behaviour). Returns `false`
/// only on serialization or SET failure, in which case nothing was
/// written and the caller should NOT bump any counter for this record.
#[tracing::instrument(skip_all, fields(brief = %record.brief_id.0))]
async fn mark_failed(conn: &mut ConnectionManager, record: &BriefStateRecord) -> bool {
    let new_record = BriefStateRecord {
        brief_id: record.brief_id.clone(),
        state: BriefState::Failed {
            reason: Reason::DaemonRestartedDuringExecution,
        },
        parent_brief_id: record.parent_brief_id.clone(),
        composition_role: record.composition_role.clone(),
        at: now(),
    };

    let json = match serde_json::to_string(&new_record) {
        Ok(j) => j,
        Err(e) => {
            tracing::warn!(brief = %record.brief_id.0, error = %e, "resume: serialize failed, skipping");
            return false;
        }
    };

    let state_key = record.brief_id.key_state();
    let log_key = record.brief_id.key_state_log();

    if let Err(e) = conn.set::<_, _, ()>(&state_key, json.as_str()).await {
        tracing::warn!(brief = %record.brief_id.0, error = %e, "resume: SET state failed, skipping");
        return false;
    }
    if let Err(e) = conn
        .xadd::<_, _, _, _, String>(&log_key, "*", &[("record", json.as_str())])
        .await
    {
        tracing::warn!(brief = %record.brief_id.0, error = %e, "resume: XADD state_log failed (state already updated)");
    }

    tracing::info!(
        brief = %record.brief_id.0,
        "resume: marked Failed {{ DaemonRestartedDuringExecution }}",
    );
    true
}

async fn scan_state_keys(conn: &mut ConnectionManager) -> Result<Vec<String>> {
    let raw =
        orchestrator_infra::redis_io::scan_match(conn, brief_state_scan_pattern(), 100).await?;
    Ok(raw.into_iter().filter(|k| k.ends_with(":state")).collect())
}

/// Extract the `agent_id` named on a brief's current `BriefState`, when the
/// state variant pins one. Post-#495-beta-b only
/// `Walking { run_data: RunData::Coder { agent_id }, .. }` carries an
/// agent_id; every other Walking variant (PrTracking, OperatorDecision,
/// None, Extension) returns `None` and the caller decides what to do
/// with the missing target.
///
/// Public so `crate::cli_abort` can reuse the same accessor when the
/// per-brief abort path needs to best-effort `podman stop`/`kill` the
/// brief's container.
#[must_use]
pub fn brief_state_agent_id(state: &BriefState) -> Option<&str> {
    match state {
        BriefState::Walking {
            run_data: RunData::Coder { agent_id },
            ..
        } => Some(agent_id.as_str()),
        _ => None,
    }
}

/// Probe whether the container backing `agent_id` is still up, reading the
/// running set through the injected [`Executor::observe`] port — the
/// backend-neutral form of the execution adapter's running-set read, keyed by the
/// reconstructed [`orchestrator_types::RunHandle`]. Returns `true` only when
/// the probe ran cleanly AND the running set named the container; a non-zero
/// exit or spawn error (encoded on the [`orchestrator_types::RunningCheck`])
/// is logged and treated as "gone" (`false`). This fail-OPEN-to-dead
/// classification is correct for the boot-time reattach scan
/// (`should_reattach`), its sole caller: the safe default there is to NOT
/// re-spawn a maybe-live container.
///
/// The reaper deliberately does NOT reuse this helper. The reaper SIGKILLs
/// on "gone", so it needs the opposite fail-safe — a flaky probe must read
/// `Uncertain`, not "gone" — and derives its own
/// [`crate::reaper_ports::ContainerLiveness`] verdict in the reaper loop,
/// classifying the SAME `Executor::observe` `RunningCheck` via
/// `from_ps_probe` (#1559). Both callers share the port's RAW three signals,
/// never one collapsed `bool` verdict — sharing a classified verdict across
/// two callers with opposite fail-safe directions was the split-brain that
/// SIGKILLed three live, under-budget coders.
pub(crate) async fn container_alive(
    executor: &Arc<dyn Executor + Send + Sync + 'static>,
    brief_id: &BriefId,
    agent_id: &str,
) -> bool {
    // Fail OPEN to dead: the boot reattach scan must NOT re-spawn a maybe-live
    // container, so a spawn error OR a non-zero exit reads "gone" (`false`). The
    // running-set read lives in the execution adapter behind the port (it logs
    // the spawn failure); this is resume's classification of the port's raw
    // signals — opposite fail-safe to the reaper's fail-CLOSED
    // `ContainerLiveness` (#1559).
    let handle = orchestrator_types::RunHandle {
        brief_id: brief_id.clone(),
        agent_id: agent_id.to_string(),
        container_name: container_name(agent_id),
    };
    let check = executor.observe(&handle).await;
    if check.spawned && !check.exit_success {
        tracing::warn!(
            agent = %agent_id,
            "resume: running-set read exited non-zero, treating container as dead",
        );
    }
    check.exit_success && check.listed
}
