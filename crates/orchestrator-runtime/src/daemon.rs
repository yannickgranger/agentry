//! Daemon: XREAD loop on `agentry:briefs`, per-brief orchestration.
//!
//! The outer loop reads briefs off Redis and dispatches each to its own
//! `tokio::spawn`d task so multiple briefs run concurrently. Within a brief,
//! `handle_brief` walks the team's `message_graph` as a DAG: roles whose
//! upstream(s) have all shipped fire concurrently via `join_all`. Rework
//! rewinds to the single upstream named by `team.incoming(role).first()`,
//! resetting that upstream and its downstream sub-DAG to pending so they
//! re-fire once the upstream re-ships.

use crate::rework_dispatch::ReworkOutcome;
use crate::{
    executor::Executor,
    lifecycle_driver,
    lifecycle_ports::TraceWriter,
    lifecycle_redis::{read_brief_state, RedisStateProjector, RedisTraceReader, RedisTraceWriter},
    outcome_processing::OutcomeProcessing,
    reaper_ports,
    workspace::BriefWorkspace,
};

// RFC v4 step 7: `compose_meta_verdict` moved to
// `crate::dispatch_on_landing`. Re-exported here for
// `tests/daemon_test.rs` which references the legacy path.
pub use crate::brief_sequencer::run;
pub use crate::brief_sequencer::{
    backfill_body_key, default_work_root, default_work_root_inner, initial_intake_cursor,
};
pub use crate::dispatch_on_landing::compose_meta_verdict;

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

use ed25519_dalek::{SigningKey, VerifyingKey};
use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_types::lifecycle::{BriefState, Reason};
use orchestrator_types::{Brief, EventVerdict, NodeId, RoleRef, TeamTopology, VerdictKind};
use redis::aio::ConnectionManager;
use std::collections::HashSet;
use std::sync::Arc;

/// Bundle of long-lived handles constructed once at daemon startup by
/// [`boot`] and consumed by [`run`].
///
/// Crate-private so the daemon boot surface stays unexported while
/// in-crate tests can still construct the context for the future
/// per-phase helpers carved out of `run` (#968).
/// The bundle of pre-constructed infra adapters the composition root
/// (`bin/orchestratord.rs`) hands to `daemon::run`. Introduced in RFC v4
/// step 3 (orchestrator-runtime cleavage) so the daemon library never
/// constructs concrete adapters and never loads keys from the filesystem
/// — both responsibilities live at the composition root.
///
/// The executor is `Arc<dyn Executor>` because it fans out per-brief
/// (each `DispatchContext` holds an `Arc::clone()` of the long-lived
/// executor). The reaper inventory + sink are `Box<dyn ...>` because
/// each is moved exactly once into the `tokio::spawn(reaper_ports::run)`
/// closure at boot — they have no fan-out site. The signing / verifying
/// keys are `Arc` because they fan out to per-brief permits and the
/// executor.
///
/// Trait-objects (not concrete types) per RFC v4 step 3 §Generic-
/// ification: the cleavage's load-bearing win is "the daemon library
/// is testable with fake adapters". Concrete-type fields would force
/// production wiring at test time; trait-object fields let
/// `tests/daemon_test.rs` (and future doubles) substitute their own
/// impls.
pub struct DaemonAdapters {
    /// Ed25519 signer used to mint per-brief work permits.
    pub signing_key: Arc<SigningKey>,
    /// Verifier handed to the executor for per-event verification.
    pub verifying_key: Arc<VerifyingKey>,
    /// `Executor` port adapter, constructed once and reused for every
    /// brief. `Arc` so per-brief dispatch contexts hold a refcount-bump
    /// clone instead of a deep copy. `dyn Executor + Send + Sync +
    /// 'static` so test doubles can substitute their own impls without
    /// touching the production wiring.
    pub executor: Arc<dyn Executor + Send + Sync + 'static>,
    /// Reaper inventory adapter (scans non-terminal `:state` records).
    /// `Box<dyn>` because moved once into the reaper task closure.
    pub reaper_inventory: Box<dyn reaper_ports::BriefInventory + Send + Sync + 'static>,
    /// Reaper sink adapter (writes the BudgetExhausted event + kills
    /// the orphan container). `Box<dyn>` because moved once into the
    /// reaper task closure.
    pub reaper_sink: Box<dyn reaper_ports::ReaperSink + Send + Sync + 'static>,
    /// Long-lived HTTP client for forge profile fetches. Constructed once at
    /// boot with the configured TLS settings; shared (cloned) across per-brief
    /// dispatch contexts so the connection pool is reused.
    pub forge_client: reqwest::Client,
}

// RFC v4 step 6: `messages_by_role_from_trace` moved to
// `lifecycle_driver::messages_by_role_from_trace` and routed through
// the `TraceReader` port. Callers in this file construct a
// `RedisTraceReader` inline at each site. The original v4 draft
// proposed threading `&mut impl TraceReader` through `handle_brief`'s
// body as a future follow-up; the post-review pass (P8a, council 4-0)
// resolved that proposal in the opposite direction by deleting the
// dead `_reader` parameter — per-call inline construction is the
// final shape, CP-8-compliant (Arc-multiplexed `ConnectionManager`).

/// Per-brief setup outputs threaded into `handle_brief`'s outer DAG loop.
///
/// Crate-private so the surface stays internal; in-crate tests can
/// construct the value directly. Fields are `pub(crate)` so the caller
/// in `handle_brief` can destructure.
pub(crate) struct BriefSetup {
    pub(crate) team: TeamTopology,
    pub(crate) resolved_profile: Option<orchestrator_types::Profile>,
}

/// Once-per-brief setup: fetch the team topology, resolve the optional
/// `.agentry/profile.toml`, list registered roles, and run the
/// dispatch-time team validation hook. Returns the team + resolved
/// profile so the caller threads them into the DAG-walk loop.
///
/// Behavior is byte-identical to the inlined block that lived inside
/// `handle_brief` before #968 W12B: same call order
/// (`fetch_team` → `repo_resolution::fetch_brief_profile` → `list_roles` → `validate`),
/// same `team_validation_failed` event payload shape, same best-effort
/// `append_trace` error handling (warn on Err, do not propagate), same
/// `Err(Error::Config(...))` rejection messages verbatim.
pub(crate) async fn setup_brief(
    conn: &mut ConnectionManager,
    brief: &Brief,
    cfg: &orchestrator_infra::Config,
    forge_client: &reqwest::Client,
) -> Result<BriefSetup> {
    let team = redis_io::fetch_team(conn, &brief.topology).await?;

    // Slice I/2b — fetch `.agentry/profile.toml` from target_repo via the
    // forge contents API. Slice I/2c threads the resolved profile through
    // to the spawner so `profile.{coder,reviewer}.tool_packs` augment the
    // matching role's `tool_packs` at spawn time. Fetch errors are NOT
    // fatal — a missing or unreachable profile downgrades to "use
    // defaults" and the brief proceeds.
    let resolved_profile =
        crate::repo_resolution::fetch_brief_profile(forge_client, brief, cfg).await;

    // Dispatch-time validation hook: catch malformed topologies before
    // spawning anything. The validator catches `roles.is_empty()` via the
    // Type check, but the explicit guard below is kept as defense-in-depth.
    let registered_roles = redis_io::list_roles(conn).await?;
    let violations = crate::team_validator::validate(&team, &registered_roles);
    if !violations.is_empty() {
        let payload = serde_json::json!({
            "msg": "team_validation_failed",
            "team": team.name.0,
            "version": team.version,
            "violations": violations
                .iter()
                .map(|v| serde_json::json!({
                    "path": v.path,
                    "kind": format!("{:?}", v.kind),
                    "detail": v.detail,
                }))
                .collect::<Vec<_>>(),
        });
        let event =
            orchestrator_types::Event::new(orchestrator_types::EventKind::Event { payload });
        let mut writer = RedisTraceWriter::new(conn.clone());
        if let Err(e) = writer.append(&brief.id, "daemon", &event).await {
            tracing::warn!(brief = %brief.id, error = %e, "append_trace for team_validation_failed failed");
        }
        return Err(Error::Config(format!(
            "team {} v{} failed validation: {} violation(s)",
            team.name.0,
            team.version,
            violations.len()
        )));
    }

    if team.roles.is_empty() {
        return Err(Error::Config(format!("team {} has no roles", team.name.0)));
    }

    Ok(BriefSetup {
        team,
        resolved_profile,
    })
}

/// Handle a single brief end-to-end via DAG walk. Returns the brief's
/// terminal-verdict kind (Shipped or Failed) so the caller can drive the DOL
/// composer.
///
/// `pub` so the captain-decide steady-state integration test
/// (`tests/captain_accept_resumes_role_chain_test.rs`) can drive the function
/// with an in-memory `Spawner` and observe that the post-`CaptainAccepted`
/// outer-loop iteration re-fires and spawns the downstream role(s) — the
/// `pub` here is the only path to pin the bug fix that replaced the early
/// `return Ok(VerdictKind::Failed)` at the `self_review_disagreed` branch
/// with a polling loop that yields back to `'outer` when the FSM advances
/// to `Walking { run_data: RunData::None, .. }`.
#[tracing::instrument(skip_all, fields(brief = %brief.id))]
pub async fn handle_brief(
    conn: &mut ConnectionManager,
    executor: &(dyn Executor + Send + Sync),
    brief: &Brief,
    cfg: &orchestrator_infra::Config,
    signing_key: &SigningKey,
    // The Executor adapter owns the verifying key now (constructed in `run`);
    // handle_brief no longer threads it into the dispatch ctx. Kept in the
    // signature so callers (and the test) are unchanged across this slice.
    _verifying_key: &VerifyingKey,
    forge_client: &reqwest::Client,
) -> Result<VerdictKind> {
    let BriefSetup {
        team,
        resolved_profile,
    } = setup_brief(conn, brief, cfg, forge_client).await?;
    tracing::info!(brief = %brief.id, "handle_brief: setup_brief returned, entering outer loop");

    // #539 phase 5c: the in-process `all_messages` accumulator is
    // GONE. The trace stream is the single source of routed messages —
    // agent outboxes are trace-persisted at spawner.rs:489 and the
    // rework synthetic findings message is appended to the trace at the
    // rework dispatch site below. `TeamContext.messages` (per-iteration)
    // and `finalize_shipped_team`'s chain-trigger both reconstruct from
    // the trace via `messages_by_role_from_trace`. Pure-projection
    // invariant satisfied: a brief's routed-message state is fully
    // derivable from `(trace stream)`, no load-bearing in-process Vec.
    // #539 phase 6: permit-narrowing overrides are NOT accumulated in
    // process — `overrides_from_messages` resolves them per-role from
    // the trace-reconstructed inbound messages at spawn time.
    // Lazily allocated on first role that declares a `workspace_mount`.
    let mut workspace: Option<BriefWorkspace> = None;
    // Track the final team-level outcome.
    let mut team_shipped = true;
    // Captured at each `team_shipped = false` break so the terminal
    // `:state` write below can name the failing role (e.g.
    // `"reviewer-claude-agentry verdict=Failed"`). Operators reading the
    // `:state` key see WHY without grepping the trace stream.
    let mut team_failure_detail: Option<String> = None;
    'outer: loop {
        // Ready set: roles whose upstream roles are all shipped and
        // that have not yet shipped themselves. Roles with zero
        // inbound edges are immediately ready.
        //
        // v2 finale (#539 phase 7b): the FSM's `Walking.evidence` is
        // the SOLE authority for shipped-status and `retry.attempt`
        // for the rework budget — the in-process `shipped_roles` /
        // `reworks_used` accumulators and the union are deleted. The
        // `await_fsm_settled` barrier at the end of each iteration
        // guarantees the driver consumed the prior batch before this
        // read, so there is no lag window. Rework is the ratified v2
        // full-reset-to-entry model (FSM empties evidence + bumps
        // retry on the ReworkNeeded RoleDone, lifecycle.rs:516-519);
        // an empty shipped-set here ⇒ ready-set recomputes from the
        // entry node ⇒ the chain re-fires from the coder.
        // `read_walking_view` returns `None` when the FSM has reached
        // a terminal state (`Shipped` / `Failed`); the outer loop must
        // exit on `None` so a post-terminal iteration does not respawn
        // the entry role into a workspace whose commit has already
        // been merged (issue #562). The verdict-kind read after
        // `'outer` derives the final return.
        let _t = std::time::Instant::now();
        let Some((ready, fsm_retry_attempt)) =
            crate::brief_execution_driver::compute_ready(conn, &brief.id, &team).await
        else {
            break 'outer;
        };
        tracing::info!(brief = %brief.id, ready_count = ready.len(), "handle_brief: compute_ready returned");
        crate::dispatch_latency::record_step(&brief.id, "compute_ready", _t);

        if ready.is_empty() {
            break;
        }

        // Issue #1000: partition ready into (runnable, precondition_skipped)
        // by evaluating each role's optional `precondition` against
        // brief.payload. Skipped roles get a synthesized RoleDone(Shipped)
        // pushed onto the trace stream (lifecycle projector folds it
        // into Walking.evidence) — saves the ~25 s per-container start
        // cost for ac-verifier-* roles when acceptance_criteria is
        // absent. The runtime degrade-to-shipped path inside the role
        // binary (ac_verifier_runner.rs:91-104) remains as the
        // architectural backstop.
        let _t = std::time::Instant::now();
        let (runnable, precondition_skipped) =
            crate::precondition::partition_by_precondition(conn, brief, &ready).await?;
        tracing::info!(brief = %brief.id, runnable_count = runnable.len(), skipped_count = precondition_skipped.len(), "handle_brief: partition_by_precondition returned");
        crate::dispatch_latency::record_step(&brief.id, "partition_by_precondition", _t);
        if !precondition_skipped.is_empty() {
            crate::precondition::synthesize_precondition_skip(
                conn,
                &brief.id,
                &precondition_skipped,
            )
            .await?;
        }
        if runnable.is_empty() {
            // Every ready role was elided by precondition. No batch to
            // dispatch; wait for the synthesised verdicts to land in
            // Walking.evidence and re-poll the ready-set on the next
            // outer iteration.
            let started_attempt = fsm_retry_attempt.unwrap_or(0);
            // await_fsm_settled wants RoleRef slices for FSM
            // settle-tracking; project the per-skip records to their
            // role refs.
            let skipped_refs: Vec<RoleRef> = precondition_skipped
                .iter()
                .map(|s| s.role_ref.clone())
                .collect();
            let settled = crate::brief_execution_driver::await_fsm_settled(
                conn,
                &brief.id,
                started_attempt,
                &skipped_refs,
                false,
            )
            .await;
            if !settled {
                team_shipped = false;
                team_failure_detail = Some(
                    "await_fsm_settled timed out after precondition-skip synthesis".to_string(),
                );
                break 'outer;
            }
            continue 'outer;
        }

        // v2 finale (#539 phase 4): trace-derived inbox probe. Scan
        // the trace stream once per iteration and group routed
        // messages by destination role; below at TeamContext
        // construction, log divergence between this trace-derived
        // slice and the in-process `all_messages` slice. Behavior is
        // unchanged this commit — in-process slice remains the
        // authoritative source. Later phase swaps the authoritative
        // source and deletes `all_messages`.
        let mut trace_reader = RedisTraceReader::new(conn.clone());
        let _t = std::time::Instant::now();
        let trace_msgs_by_role =
            lifecycle_driver::messages_by_role_from_trace(&mut trace_reader, &brief.id).await;
        tracing::info!(brief = %brief.id, role_count = trace_msgs_by_role.len(), "handle_brief: messages_by_role_from_trace returned");
        crate::dispatch_latency::record_step(&brief.id, "messages_by_role_from_trace", _t);
        tracing::info!(brief = %brief.id, "handle_brief: entering prepare_runs");

        let _t = std::time::Instant::now();
        let runs = crate::brief_execution_driver::prepare_runs(
            conn,
            brief,
            &team,
            &runnable,
            signing_key,
            cfg,
            &mut workspace,
            &trace_msgs_by_role,
        )
        .await?;
        crate::dispatch_latency::record_step(&brief.id, "prepare_runs", _t);

        let outcomes = crate::brief_execution_driver::fan_out_runs(
            executor,
            &runs,
            brief,
            cfg,
            &resolved_profile,
        )
        .await;

        // Outcome processing pass: classify each role's verdict for the
        // state-update phase, handling the F6 self-review-disagreed
        // escalation arm in-place. See `outcome_processing::process_outcomes` for the F6
        // branch detail; here we just dispatch on the three return
        // paths (classified vs F6-yielded vs F6-rejected).
        let (shipped_in_batch, reworks, failures) =
            match crate::outcome_processing::process_outcomes(
                &runs,
                outcomes,
                brief,
                conn,
                &mut workspace,
            )
            .await?
            {
                OutcomeProcessing::Classified {
                    shipped_in_batch,
                    reworks,
                    failures,
                } => (shipped_in_batch, reworks, failures),
                OutcomeProcessing::F6YieldedToFsmAdvance => continue 'outer,
                OutcomeProcessing::F6CaptainRejected => return Ok(VerdictKind::Failed),
            };

        // #539 phase 7b: shipped-status is the FSM's `Walking.evidence`
        // alone (read at loop top via `read_walking_view`); the
        // in-process `shipped_roles` accumulator is deleted. The batch's
        // Shipped roles are still tracked locally in `shipped_in_batch`
        // — not as a source of truth, but as the `expect_shipped`
        // argument to the end-of-iteration `await_fsm_settled` barrier.

        // Reworks: rewind to the single upstream. v2 finale (#539
        // phase 7b): the FSM's `Walking.retry.attempt` is the sole
        // rework counter (the in-process `reworks_used` is deleted).
        // The barrier guarantees `fsm_retry_attempt` reflects the prior
        // batch, so it can be used directly without a max() against a
        // local mirror.
        let effective_reworks_used = fsm_retry_attempt.unwrap_or(0);
        // Barrier inputs (#539 phase 7b): the FSM attempt observed at
        // iteration top, whether this batch dispatched a rework, and
        // the roles that shipped this batch — passed to
        // `await_fsm_settled` at the end of the iteration.
        let started_attempt = fsm_retry_attempt.unwrap_or(0);
        let had_rework = !reworks.is_empty();
        let rewound_subdags: HashSet<RoleRef> = match crate::rework_dispatch::dispatch_reworks(
            reworks,
            brief,
            &team,
            effective_reworks_used,
            fsm_retry_attempt,
            conn,
        )
        .await?
        {
            ReworkOutcome::Dispatched { rewound_subdags } => rewound_subdags,
            ReworkOutcome::BudgetExhaustedOrNoUpstream { detail } => {
                team_shipped = false;
                team_failure_detail = Some(detail);
                break 'outer;
            }
        };

        // Failures: only fatal if not already part of an active rewind
        // sub-DAG (in which case the failure is squashed and the role
        // re-fires once its upstream re-ships). The role's
        // `Verdict.reason` (typically a `cause:<slug>` string emitted
        // by the runner via `DoneReason.cause`, see #1176 / #1189) is
        // appended to the detail when present so the operator-visible
        // terminal `:state` surface carries the diagnostic slug, not
        // just the role name.
        for (failed_role, failed_reason) in &failures {
            if !rewound_subdags.contains(failed_role) {
                team_shipped = false;
                team_failure_detail = Some(crate::brief_execution_driver::format_failure_detail(
                    failed_role,
                    failed_reason.as_deref(),
                ));
                break 'outer;
            }
        }

        // #539 phase 7b sync barrier: wait until the FSM driver has
        // consumed this batch before the next iteration's
        // `read_walking_view` reads `Walking.evidence`. Without this
        // the loop would read stale FSM state (the deleted in-process
        // accumulators previously covered that lag window). Bounded;
        // see `await_fsm_settled` / `fsm_settled`.
        //
        // On timeout the brief MUST fail: proceeding with stale
        // `Walking.evidence` causes the loop to respawn already-shipped
        // roles, whose second-run coder correctly emits `no_changes`
        // and fails the team — discarding the first run's valid
        // commit. That was the root cause of every trivial-doc brief
        // failure on `agentry-self-host-v0` between #559 landing and
        // this fix.
        // Issue #1000: include precondition-skipped roles in the
        // barrier's expect_shipped set so the next iteration's
        // compute_ready reads Walking.evidence that reflects BOTH the
        // dispatched batch's outcomes and the synthesised skips.
        // Per #1193: precondition_skipped now carries the unsatisfied
        // pointer alongside the role_ref; project to role refs for the
        // FSM settle barrier (which only cares about the role
        // identity).
        let mut expect_shipped: Vec<RoleRef> =
            Vec::with_capacity(shipped_in_batch.len() + precondition_skipped.len());
        expect_shipped.extend(shipped_in_batch.iter().cloned());
        expect_shipped.extend(precondition_skipped.iter().map(|s| s.role_ref.clone()));
        let settled = crate::brief_execution_driver::await_fsm_settled(
            conn,
            &brief.id,
            started_attempt,
            &expect_shipped,
            had_rework,
        )
        .await;
        if !settled {
            team_shipped = false;
            team_failure_detail = Some(format!(
                "fsm_settled barrier timeout after ~10min (started_attempt={started_attempt} \
                 had_rework={had_rework} expect_shipped={expect_shipped_count})",
                expect_shipped_count = expect_shipped.len()
            ));
            break 'outer;
        }
    }

    // Success requires the terminal role to have shipped — read from
    // the FSM (the in-process `shipped_roles` is deleted, #539 7b).
    // The walker only reaches `BriefState::Shipped` when the terminal
    // node ships; a non-terminal `Walking` with the terminal role
    // already `Shipped` in evidence is the equivalent pre-collapse
    // success signal. Anything else (Failed, Submitted, Walking
    // without the terminal role shipped) is a non-ship.
    if team_shipped {
        let terminal_shipped = match read_brief_state(conn, &brief.id).await {
            Ok(Some(rec)) => match rec.state {
                BriefState::Shipped => true,
                BriefState::Walking { evidence, .. } => evidence
                    .get(&NodeId(team.terminal_role.name.0.clone()))
                    .map(|v| matches!(v, EventVerdict::Shipped))
                    .unwrap_or(false),
                _ => false,
            },
            Ok(None) => false,
            Err(e) => {
                tracing::warn!(
                    brief = %brief.id,
                    error = %e,
                    "terminal-role FSM read failed; treating as non-ship"
                );
                false
            }
        };
        if !terminal_shipped {
            team_shipped = false;
            team_failure_detail = Some(format!(
                "terminal role {} did not ship",
                team.terminal_role.name
            ));
        }
    }

    // Bail early on team failure — no chain-trigger. The workspace is
    // intentionally NOT torn down here: the lifecycle FSM's
    // `lifecycle_driver::cleanup_failed_brief` is the canonical
    // terminal-Failed cleanup site (see L.4 / EPIC #246). It removes
    // both the worktree dir and the `auto/<brief_id>` branch once the
    // FSM observes the terminal Failed transition. The log message here
    // names that handoff so an operator grepping the log still finds a
    // pointer to where cleanup actually runs.
    if !team_shipped {
        // Atomically write `BriefState::Failed { AcceptanceFailed }` to
        // `:state` BEFORE returning. Without this, the FSM driver's
        // projector path may never observe a terminating event (the
        // outer loop returns first and the late-reviewer-in-Reworking
        // branch parks the FSM), leaving the reaper firing
        // BudgetExhausted forever on a brief whose container is long
        // gone. See brief: zombie :state — terminal disposition must
        // atomically write Failed.
        let detail = team_failure_detail.clone().unwrap_or_else(|| {
            "team-orchestration declared failure without per-role detail".to_string()
        });
        let failed_state = BriefState::Failed {
            reason: Reason::AcceptanceFailed {
                detail: detail.clone(),
            },
        };
        let mut projector = RedisStateProjector::new(conn.clone(), brief.id.clone());
        crate::brief_execution_driver::write_team_terminal_state(
            &mut projector,
            &brief.id,
            failed_state.clone(),
            "team-orchestration-failed",
        )
        .await;
        // Symmetric Failed verdict emission. The FSM driver's
        // projector_task never observes this transition (no synthetic
        // event is pushed to the trace stream for a team-aggregate
        // failure), so without this call `agentry:verdicts` is silent
        // on every team-orchestration Failed disposition and the dream
        // listener never sees the failure. Errors are logged but NOT
        // propagated — the brief's :state already records the terminal
        // disposition definitively; verdict-stream emission is for
        // downstream observability and a Redis hiccup must not mask
        // the underlying failure verdict.
        if let Err(e) =
            crate::lifecycle_driver::emit_terminal_verdict(conn, &brief.id, &failed_state, None)
                .await
        {
            tracing::error!(
                brief = %brief.id,
                error = %e,
                "team-orchestration: terminal Failed verdict emission failed"
            );
        }
        if let Some(ws) = workspace.take() {
            tracing::info!(
                brief = %brief.id,
                path = %ws.host_path.display(),
                detail = %detail,
                "workspace handoff: lifecycle FSM driver cleans up on terminal Failed"
            );
        }
        return Ok(VerdictKind::Failed);
    }

    // Atomically write `BriefState::Shipped` to `:state` BEFORE
    // returning. Without this, the FSM driver may still be parked on
    // `source.next().await` when the team-orchestration outer loop
    // declares team_shipped=true and tears down the workspace, leaving
    // the reaper firing BudgetExhausted on a brief that has shipped.
    {
        let mut projector = RedisStateProjector::new(conn.clone(), brief.id.clone());
        crate::brief_execution_driver::write_team_terminal_state(
            &mut projector,
            &brief.id,
            BriefState::Shipped,
            "team-orchestration-shipped",
        )
        .await;
    }
    // Defensive Shipped verdict emission. The FSM-driven projector_task
    // ALSO emits Shipped on the BriefState::Shipped transition (via the
    // reviewer's RoleDone(Shipped) trace event), and the SETNX flag
    // inside `emit_terminal_verdict` prevents double-emission — whichever
    // path emits first wins. The defensive layer guarantees emission
    // even if a future topology has no per-role RoleDone trace.
    if let Err(e) =
        crate::lifecycle_driver::emit_terminal_verdict(conn, &brief.id, &BriefState::Shipped, None)
            .await
    {
        tracing::error!(
            brief = %brief.id,
            error = %e,
            "team-orchestration: terminal Shipped verdict emission failed (defensive)"
        );
    }

    // Chain-trigger BEFORE workspace destruction: chain paths often live
    // INSIDE the workspace (e.g. planner emits next_brief_refs into
    // <workspace>/planner-children/), so file reads must complete while the
    // workspace still exists. Destruction follows once every brief is parsed
    // into memory and submitted to Redis.
    crate::brief_execution_driver::finalize_shipped_team(conn, brief, workspace.take()).await?;

    Ok(VerdictKind::Shipped)
}

// ---------------------------------------------------------------------------
// Daemon-Orchestrated Lifecycle (DOL) — see closes #50.
//
// Three Redis keys per meta-brief:
// * `agentry:brief:<meta_id>:children_pending`  (set of child brief ids)
// * `agentry:brief:<meta_id>:children_verdicts` (list of JSON Verdicts)
// * `agentry:brief:<meta_id>:verifier_pending`  (single brief id, optional)
// * `agentry:brief:<meta_id>:verifier_verdict`  (single JSON Verdict, optional)
//
// `submit_brief` registers parent_brief children in the pending set BEFORE the
// XADD so a child can never reach terminal verdict ahead of its registration.
// `dol_on_brief_terminal` runs after `handle_brief` returns and:
// * if the brief has `payload.verifies_brief_id` → it IS a verifier; record
//   its verdict against the meta-brief and call `compose_meta_verdict`;
// * else if it has `parent_brief = meta_id` → record its verdict in the meta's
//   children_verdicts list, decrement pending; if pending hit 0, call
//   `on_all_children_resolved`.
// `on_all_children_resolved` synthesizes a verifier brief if the meta-brief
// declared `success_criteria`, otherwise composes immediately.
// `compose_meta_verdict` reads the accumulated state, picks a final
// kind+reason via the pure `compose_verdict_parts`, emits one Verdict for the
// meta-brief on `agentry:verdicts`, and deletes the four helper keys.
// ---------------------------------------------------------------------------
