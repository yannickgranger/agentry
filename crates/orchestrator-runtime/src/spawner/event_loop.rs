//! Agent stdout event loop + post-loop teardown for
//! [`super::PodmanSpawner::run_agent`] — permit enforcement, trace mirroring,
//! verdict computation, exit attribution, and the detach-vs-sync finalize
//! split (issue #999).
//!
//! Mechanically relocated from the spawner module root (#1949 S1-S3);
//! behaviourally identical to the bytes it replaced.

use super::{AgentHandle, AgentOutcome, TraceWriterFactory};
use orchestrator_infra::{Error, Result};
use orchestrator_types::{
    AgentRole, Brief, BriefId, Event, EventKind, RoutedMessage, Verdict, VerdictKind, WorkPermit,
};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;

/// True when `finalize` can compute the verdict from the terminal event alone
/// and detach the container's stderr-drain + `child.wait()` + `terminated`
/// trace-event append into a background task — releasing the spawner
/// future so the daemon's batch-`join_all` resolves and the next batch
/// dispatches without waiting on podman's exit bookkeeping.
///
/// The detach is safe ONLY when the verdict is fully determined by the
/// `terminal` event:
///
/// * `terminal.is_some()` — the role emitted a `done` event before exiting.
///   When `None`, [`compute_verdict`] attributes the exit via
///   [`AgentExitAttribution`] (which needs the real `exit_code`), so the
///   verdict cannot be constructed without waiting for `child.wait()`.
/// * `!timed_out` — wall-clock budget exceeded means the read loop was
///   dropped, the spawner called `podman stop -t 1`, and finalize must
///   wait synchronously for the kill to resolve. A spurious terminal
///   event captured in the same race (rare) does not unlock the fast
///   path: keeping the kill synchronous preserves the existing
///   timeout-cleanup ordering.
/// * `permit_violation.is_none()` — a permit violation likewise killed
///   the container mid-stream; the verdict is constructed from the
///   violation string and the cleanup is synchronous for the same
///   reason as the timeout path.
///
/// * `!recon_pass` — the recon pass of the #1499 two-pass coder
///   lifecycle runs suppressed, and `LocalPodmanExecutor::dispatch` spawns
///   the write pass IMMEDIATELY after `run_agent` returns, reusing the SAME
///   `agentry-<agent_id>` container name (one permit/agent_id per brief).
///   Detaching the recon pass's teardown into a background task lets
///   `run_agent` return before the recon container has exited and its
///   `podman run --rm` removal has completed, so the write pass's
///   `podman run --name agentry-<agent_id>` collides with the still-present
///   recon container and exits 125. The recon pass MUST finalize
///   synchronously (await `child.wait()`, by which point `--rm` has removed
///   the container) so the name is free before the write pass spawns.
///
/// **pub** so the peer test in `tests/spawner_detach_teardown_test.rs`
/// can pin the predicate; promoting visibility matches the migration
/// recipe documented at the top of `tests/spawner_test.rs` (the arch
/// ban on inline `#[cfg(test)]` items in `src/` forces helpers we want
/// to pin from outside the module to be `pub`). Issue #999.
#[must_use]
pub fn should_detach_finalize(
    terminal: Option<&Event>,
    timed_out: bool,
    permit_violation: Option<&str>,
    recon_pass: bool,
) -> bool {
    terminal.is_some() && !timed_out && permit_violation.is_none() && !recon_pass
}

/// Aggregated result of [`pump_events`]: everything `finalize` needs to
/// build the final [`AgentOutcome`].
///
/// `timed_out` is `true` when the read loop was killed by the wall-clock
/// guard (`permit.max_wall_seconds`); on that path the other fields are
/// the empty defaults because the inner future was dropped mid-iteration
/// (no chance to return partial state — preserved behaviour).
///
/// File-private. Field visibility is also private — `pump_events` and
/// `finalize` are siblings in the same module and access via struct-pattern
/// destructure.
pub(super) struct EventLoopOutcome {
    timed_out: bool,
    terminal: Option<Event>,
    permit_violation: Option<String>,
    outbox: Vec<RoutedMessage>,
    findings: Vec<orchestrator_types::ReviewFinding>,
}

/// Disposition of a single parsed NDJSON line, returned by
/// [`process_event_line`] so the `pump_events` read loop is a thin dispatch.
///
/// File-private: an implementation detail of `pump_events` (itself an
/// implementation detail of `PodmanSpawner::run_agent`, covered by
/// `specs/concepts/spawner.md ## PodmanSpawner`). A `pub` item here would
/// mandate a spec H2.
enum LinePump {
    /// Non-terminal, non-violating event already appended to the trace —
    /// continue reading.
    Continue,
    /// Terminal event already appended to the trace — short-circuit the loop.
    Terminal(Event),
    /// Permit violation: the violating event was appended to the trace and
    /// the container was `podman stop`ped. Carries the rejection reason for
    /// `EventLoopOutcome.permit_violation`. Short-circuits the loop.
    Violated(String),
}

/// Borrowed context for [`process_event_line`]: the permit, identity, and
/// container reference that each event line in the agent stdout stream needs.
struct EventLineCtx<'a> {
    permit: &'a WorkPermit,
    brief: &'a Brief,
    role: &'a AgentRole,
    agent_id: &'a str,
    container_name: &'a str,
    trace_writer_factory: &'a TraceWriterFactory,
}

/// Process one parsed `Event` from the agent stdout stream: enforce the
/// permit on `ToolCall` events, accumulate `Message`/`Finding` payloads into
/// `outbox`/`findings`, append the event to the trace, and report whether the
/// caller should continue, stop on a terminal event, or stop on a permit
/// violation.
///
/// Loop semantics preserved verbatim from the pre-extraction inline body:
/// - `ToolCall`: `append_audit` failure is warn-and-skip (audit entry
///   dropped, processing continues); `check_tool_call` failure records the
///   reason, appends the violating event to the trace (`?`-propagating
///   `redis_io` write errors), `podman stop -t 1 <container>`s the container,
///   and returns `Violated` (the caller breaks). On the violation path the
///   event is NOT collected into outbox/findings and the normal trace append
///   below is skipped — matching the original `break`-before-fallthrough.
/// - `Message`/`Finding`: collected into `outbox`/`findings`.
/// - Every non-violating event is appended to the trace (`?`-propagating
///   `redis_io` write errors), then terminal events return `Terminal`.
///
/// File-private. `?` here propagates only `redis_io` trace-append errors,
/// exactly as the inline loop body did.
async fn process_event_line(
    ev: Event,
    ctx: &EventLineCtx<'_>,
    conn: &mut ConnectionManager,
    outbox: &mut Vec<RoutedMessage>,
    findings: &mut Vec<orchestrator_types::ReviewFinding>,
) -> Result<LinePump> {
    // Enforce permit on tool calls: any call outside the allowlist OR outside
    // the narrowed fs scope kills the container.
    if let EventKind::ToolCall { call } = &ev.kind {
        if let Err(e) =
            append_audit(conn, &ctx.brief.id, ctx.agent_id, &call.tool, &call.args).await
        {
            tracing::warn!(brief = %ctx.brief.id, agent = %ctx.agent_id, tool = %call.tool, error = %e, "spawner: append_audit failed; audit-stream entry dropped for this tool call");
        }
        if let Err(reason) = orchestrator_types::check_tool_call(ctx.permit, &call.tool, &call.args)
        {
            tracing::warn!(
                brief = %ctx.brief.id,
                agent = %ctx.agent_id,
                tool = %call.tool,
                reason = %reason,
                "permit violation — killing container"
            );
            let mut writer = (ctx.trace_writer_factory)(conn.clone());
            writer
                .append(&ctx.brief.id, ctx.agent_id, &ev)
                .await
                .map_err(|e| {
                    Error::Spawn(format!(
                        "trace write for permit-violation event failed: {e}"
                    ))
                })?;
            let _ = tokio::process::Command::new("podman")
                .args(["stop", "-t", "1", ctx.container_name])
                .output()
                .await;
            return Ok(LinePump::Violated(reason));
        }
    }
    // Collect outbox messages for downstream routing.
    if let EventKind::Message { to, payload } = &ev.kind {
        outbox.push(RoutedMessage {
            from: ctx.role.name.0.clone(),
            to: to.clone(),
            payload: payload.clone(),
            at: ev.at,
        });
    }
    // Accumulate findings for attachment to ReworkNeeded verdict.
    if let EventKind::Finding { finding } = &ev.kind {
        findings.push(finding.clone());
    }
    let mut writer = (ctx.trace_writer_factory)(conn.clone());
    writer
        .append(&ctx.brief.id, ctx.agent_id, &ev)
        .await
        .map_err(|e| Error::Spawn(format!("trace write for agent event failed: {e}")))?;
    if ev.is_terminal() {
        return Ok(LinePump::Terminal(ev));
    }
    Ok(LinePump::Continue)
}

/// Drive the agent's stdout NDJSON stream until a terminal event lands,
/// a permit violation fires, the wall-clock budget elapses, or the stream
/// closes. The single security-load-bearing site for `check_tool_call` —
/// any `ToolCall` whose `(tool, args)` fail the permit predicate is
/// audited to Redis, the container is killed (`podman stop -t 1
/// <container>`), the violation reason is recorded into the returned
/// `EventLoopOutcome.permit_violation`, and the loop breaks.
///
/// Loop semantics:
/// - **Outer wall-clock wrap** — short-circuit on `permit.max_wall_seconds`.
///   On elapsed, the inner future is dropped (releasing the reader + the
///   `&mut ConnectionManager` borrow), the container is `podman stop`ped
///   to unblock `child.wait()` in [`finalize`], and the outcome carries
///   `timed_out = true` with all other fields empty (preserved behaviour
///   of the pre-extraction inline-tuple shape).
/// - **Inner per-line loop** — continue-on-malformed (warn + skip);
///   short-circuit on permit violation OR terminal event. `?` inside the
///   loop only propagates `redis_io::append_trace` errors, mirroring the
///   pre-extraction behaviour exactly.
///
/// Behaviour-preserving extraction from `PodmanSpawner::run_agent`
/// (godobj sweep W20 of #968 §3 Phase 6). File-private — `pub` would
/// mandate a `## PumpEvents` H2 in `specs/concepts/spawner.md`; the
/// helper is an implementation detail of `PodmanSpawner::run_agent`
/// (already covered by `## PodmanSpawner`).
// Threads the injected `trace_writer_factory` alongside `conn` (it travels with
// the connection to every trace-append site); that pushes the existing
// conn-carrying signature one arg over the lint's 7.
#[allow(clippy::too_many_arguments)]
pub(super) async fn pump_events(
    stdout: tokio::process::ChildStdout,
    permit: &WorkPermit,
    brief: &Brief,
    role: &AgentRole,
    agent_id: &str,
    container_name: &str,
    conn: &mut ConnectionManager,
    trace_writer_factory: &TraceWriterFactory,
) -> Result<EventLoopOutcome> {
    let mut reader = BufReader::new(stdout).lines();

    // The read loop is wrapped in `tokio::time::timeout(permit.max_wall_seconds)`
    // so a hung agent (network stall, runaway script) cannot stall the daemon.
    // The inner future owns `reader` and mutably borrows `conn`; on elapsed
    // the future is dropped, releasing both, and we `podman stop` the
    // container by name to unblock `child.wait()` in `finalize`.
    let read_fut = async {
        let ctx = EventLineCtx {
            permit,
            brief,
            role,
            agent_id,
            container_name,
            trace_writer_factory,
        };
        let mut terminal: Option<Event> = None;
        let mut permit_violation: Option<String> = None;
        let mut outbox: Vec<RoutedMessage> = Vec::new();
        let mut findings: Vec<orchestrator_types::ReviewFinding> = Vec::new();
        while let Some(line) = reader.next_line().await? {
            if line.is_empty() {
                continue;
            }
            let ev = match serde_json::from_str::<Event>(&line) {
                Ok(ev) => ev,
                Err(err) => {
                    tracing::warn!(line=%line, error=%err, "skipped malformed event");
                    continue;
                }
            };
            match process_event_line(ev, &ctx, conn, &mut outbox, &mut findings).await? {
                LinePump::Continue => {}
                LinePump::Terminal(ev) => {
                    terminal = Some(ev);
                    break;
                }
                LinePump::Violated(reason) => {
                    permit_violation = Some(reason);
                    break;
                }
            }
        }
        Ok::<
            (
                Option<Event>,
                Option<String>,
                Vec<RoutedMessage>,
                Vec<orchestrator_types::ReviewFinding>,
            ),
            Error,
        >((terminal, permit_violation, outbox, findings))
    };

    let (timed_out, terminal, permit_violation, outbox, findings) = match permit.max_wall_seconds {
        Some(secs) => match tokio::time::timeout(Duration::from_secs(secs), read_fut).await {
            Ok(Ok((t, pv, ob, fi))) => (false, t, pv, ob, fi),
            Ok(Err(e)) => return Err(e),
            Err(_elapsed) => {
                tracing::warn!(
                    brief = %brief.id,
                    agent = %agent_id,
                    seconds = secs,
                    "wall-clock budget exceeded — stopping container"
                );
                let _ = tokio::process::Command::new("podman")
                    .args(["stop", "-t", "1", container_name])
                    .output()
                    .await;
                (true, None, None, Vec::new(), Vec::new())
            }
        },
        None => {
            let (t, pv, ob, fi) = read_fut.await?;
            (false, t, pv, ob, fi)
        }
    };

    Ok(EventLoopOutcome {
        timed_out,
        terminal,
        permit_violation,
        outbox,
        findings,
    })
}

/// Borrowed identity and behavior flags threaded from `run_agent` into
/// [`finalize`] and its downstream helpers.
pub(super) struct FinalizeCtx<'a> {
    pub(super) brief: &'a Brief,
    pub(super) agent_id: &'a str,
    pub(super) recon_pass: bool,
}

/// Post-event-loop teardown for a spawned agent container.
///
/// Computes the final [`Verdict`] via [`compute_verdict`], builds the
/// [`AgentOutcome`], and either runs the cleanup synchronously
/// (stderr drain + `child.wait()` + `terminated` trace-event append) or
/// detaches it into a `tokio::spawn` background task — the branch is
/// gated by [`should_detach_finalize`].
///
/// On the detach path the daemon's batch-`join_all` resolves as soon as
/// the verdict is known (no podman teardown blocking on next-batch
/// dispatch — issue #999). The background task continues to drain stderr
/// (debug log only), await `child.wait()`, and append the `terminated`
/// trace event with the real `exit_code`. The `terminated` event may
/// therefore arrive on the trace stream AFTER the daemon has already
/// observed the verdict and advanced the FSM — this is documented in
/// `specs/concepts/spawner.md ## PodmanSpawner`'s operational invariants.
///
/// Extracted from `PodmanSpawner::run_agent` (godobj sweep W11C of #968);
/// issue #999 added the detach branch.
pub(super) async fn finalize(
    mut child: Child,
    name: String,
    ctx: FinalizeCtx<'_>,
    conn: &mut ConnectionManager,
    outcome: EventLoopOutcome,
    trace_writer_factory: &TraceWriterFactory,
) -> Result<AgentOutcome> {
    let FinalizeCtx {
        brief,
        agent_id,
        recon_pass,
    } = ctx;
    let EventLoopOutcome {
        timed_out,
        terminal,
        permit_violation,
        outbox,
        findings,
    } = outcome;
    if should_detach_finalize(
        terminal.as_ref(),
        timed_out,
        permit_violation.as_deref(),
        recon_pass,
    ) {
        let verdict = compute_verdict(
            &brief.id,
            timed_out,
            permit_violation.as_deref(),
            terminal.as_ref(),
            // exit_code not load-bearing on this path — terminal event
            // carries the verdict. The background task records the real
            // exit_code into the `terminated` trace event for audit.
            None,
            findings,
        );
        let handle = AgentHandle {
            agent_id: agent_id.to_string(),
            container_name: name.clone(),
        };
        let bg_brief_id = brief.id.clone();
        let bg_agent_id = agent_id.to_string();
        let bg_verdict_label = verdict_kind_label(&verdict);
        // Outcome-seam transit (detach path): a terminal event carried the
        // verdict, so the agent crossed the seam cleanly; exit_code is not
        // load-bearing here and is recorded later on the `terminated` trace
        // event by the background task. Debug-level so the happy path is
        // visible in debug mode without flooding default logs.
        tracing::debug!(
            target: "outcome_seam",
            brief = %brief.id.0,
            agent = %agent_id,
            terminal_event = true,
            verdict = %bg_verdict_label,
            "outcome seam (detach path): terminal event -> verdict"
        );
        let mut bg_conn = conn.clone();
        let bg_trace_writer_factory = std::sync::Arc::clone(trace_writer_factory);
        tokio::spawn(async move {
            background_teardown(
                child,
                bg_brief_id,
                bg_agent_id,
                name,
                bg_verdict_label,
                &mut bg_conn,
                recon_pass,
                bg_trace_writer_factory,
            )
            .await;
        });
        return Ok(AgentOutcome {
            handle,
            verdict,
            outbox,
        });
    }

    // Sync path: no terminal event, or timed_out, or permit_violation.
    // exit_code (or the container's kill confirmation) is load-bearing
    // for the verdict / cleanup ordering, so we must wait inline.
    drain_child_stderr(&mut child).await;

    let status = child.wait().await?;

    let verdict = compute_verdict(
        &brief.id,
        timed_out,
        permit_violation.as_deref(),
        terminal.as_ref(),
        status.code(),
        findings,
    );
    let verdict_label = verdict_kind_label(&verdict);

    let attribution = sync_exit_attribution(
        terminal.as_ref(),
        timed_out,
        permit_violation.as_deref(),
        status.code(),
    );
    tracing::info!(
        target: "outcome_seam",
        brief = %brief.id.0,
        agent = %agent_id,
        terminal_event = terminal.is_some(),
        timed_out,
        exit_code = ?status.code(),
        attribution = ?attribution,
        verdict = %verdict_label,
        "outcome seam (sync path): observed container exit -> verdict"
    );

    append_terminated_event(
        conn,
        &brief.id,
        agent_id,
        &verdict_label,
        status.code(),
        recon_pass,
        trace_writer_factory,
    )
    .await?;

    Ok(AgentOutcome {
        handle: AgentHandle {
            agent_id: agent_id.to_string(),
            container_name: name,
        },
        verdict,
        outbox,
    })
}

/// Lowercased debug label of a verdict kind, shared by the detach and
/// sync outcome-seam emits and the `terminated` trace event.
fn verdict_kind_label(verdict: &Verdict) -> String {
    format!("{:?}", verdict.kind).to_lowercase()
}

/// Drain the child's stderr to a debug log before the inline
/// `child.wait()` on `finalize`'s sync path.
async fn drain_child_stderr(child: &mut Child) {
    if let Some(mut stderr) = child.stderr.take() {
        let mut buf = Vec::new();
        use tokio::io::AsyncReadExt;
        if let Err(e) = stderr.read_to_end(&mut buf).await {
            tracing::debug!(error = %e, "stderr drain failed (process likely exited)");
        }
        if !buf.is_empty() {
            tracing::debug!(stderr = %String::from_utf8_lossy(&buf), "agent stderr");
        }
    }
}

/// Outcome-seam attribution (sync path): the agent crossed the seam WITHOUT
/// a clean detach (no terminal `done` event, OR timed out, OR a permit
/// fence). ONLY the genuine no-`done` branch gets an attributed kill cause.
/// On the timed-out / permit paths the spawner ITSELF initiated the stop,
/// so attributing an external kill there would be a lie; attribution
/// stays `None`.
fn sync_exit_attribution(
    terminal: Option<&Event>,
    timed_out: bool,
    permit_violation: Option<&str>,
    exit_code: Option<i32>,
) -> Option<AgentExitAttribution> {
    if terminal.is_none() && !timed_out && permit_violation.is_none() {
        Some(AgentExitAttribution::classify(exit_code))
    } else {
        None
    }
}

/// Append the FSM-visible `terminated` trace event on `finalize`'s sync
/// path. On a recon pass (`recon_pass`) the append is skipped:
/// the container has already been torn down (stderr drained +
/// `child.wait()`); only the FSM-visible terminal bookkeeping is elided.
async fn append_terminated_event(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    agent_id: &str,
    verdict_label: &str,
    exit_code: Option<i32>,
    recon_pass: bool,
    trace_writer_factory: &TraceWriterFactory,
) -> Result<()> {
    if recon_pass {
        return Ok(());
    }
    let term_ev = Event::new(EventKind::Event {
        payload: serde_json::json!({
            "agent_event": "terminated",
            "verdict": verdict_label,
            "exit_code": exit_code,
        }),
    });
    let mut writer = (trace_writer_factory)(conn.clone());
    writer
        .append(brief_id, agent_id, &term_ev)
        .await
        .map_err(|e| Error::Spawn(format!("trace write for terminated event failed: {e}")))
}

/// The detach-path cleanup: drain stderr (debug log only), await
/// `child.wait()`, and append the `terminated` trace event with the
/// real exit_code. Continues silently on Redis errors — the daemon has
/// already observed the verdict via `AgentOutcome`, so the `terminated`
/// event is observability-only and must not panic or unwind into the
/// background runtime. See [`finalize`] for the detach-vs-sync split.
// The detach-path teardown takes the owned `trace_writer_factory` (moved into
// the spawned task alongside the owned `conn` clone); that pushes its existing
// signature one arg over the lint's 7.
#[allow(clippy::too_many_arguments)]
async fn background_teardown(
    mut child: Child,
    brief_id: BriefId,
    agent_id: String,
    container_name: String,
    verdict_label: String,
    conn: &mut ConnectionManager,
    recon_pass: bool,
    trace_writer_factory: TraceWriterFactory,
) {
    if let Some(mut stderr) = child.stderr.take() {
        let mut buf = Vec::new();
        use tokio::io::AsyncReadExt;
        if let Err(e) = stderr.read_to_end(&mut buf).await {
            tracing::debug!(brief = %brief_id, agent = %agent_id, error = %e, "stderr drain failed during background_teardown (process likely exited)");
        }
        if !buf.is_empty() {
            tracing::debug!(
                stderr = %String::from_utf8_lossy(&buf),
                brief = %brief_id,
                agent = %agent_id,
                container = %container_name,
                "agent stderr (post-detach)"
            );
        }
    }
    let exit_code = match child.wait().await {
        Ok(s) => s.code(),
        Err(e) => {
            tracing::warn!(
                error = %e,
                brief = %brief_id,
                agent = %agent_id,
                container = %container_name,
                "background_teardown: child.wait failed"
            );
            None
        }
    };
    // Recon pass: the container is now fully torn down (stderr drained +
    // `child.wait()` above), but the FSM/projector MUST NOT see this
    // pass's terminal event. Skip the `terminated` trace append on the
    // detach path too — mirrors the sync-path elide in `finalize`.
    if recon_pass {
        return;
    }
    let term_ev = Event::new(EventKind::Event {
        payload: serde_json::json!({
            "agent_event": "terminated",
            "verdict": verdict_label,
            "exit_code": exit_code,
        }),
    });
    // RFC v4 step 5 council CP-8: the prior warn-and-continue policy at
    // this site was a load-bearing-inconsistency bug. Trace writes are
    // load-bearing for the FSM; the post-RFC-v4 invariant is that all
    // trace-write callers short-circuit on failure. The owned-Clone
    // shape (writer is moved in from a per-call conn.clone()) per CP-8
    // makes this trivial; no Arc<Mutex<>> is introduced.
    let mut writer = (trace_writer_factory)(conn.clone());
    if let Err(e) = writer.append(&brief_id, &agent_id, &term_ev).await {
        tracing::warn!(
            error = %e,
            brief = %brief_id,
            agent = %agent_id,
            "background_teardown: trace write for terminated event failed (load-bearing per RFC v4 CP-8 but surrounding teardown is best-effort so logged not propagated)"
        );
    }
}

/// Kill-cause attribution for a container that exited carrying no terminal
/// `done` event. Decodes the podman/OS exit code so a signalled death
/// (`128 + N`, e.g. `137 = SIGKILL`) is named and explicitly distinguished
/// from a self-exit. In [`compute_verdict`] this branch is only reached when
/// the spawner did NOT initiate the stop (no wall-clock `timed_out`, no
/// permit violation), so a signalled death here is by definition external —
/// the reaper, a `dev-down`/redeploy sweep, the OOM-killer, or a manual
/// `podman stop/kill`. Recording that, instead of the prior opaque
/// `code=137`, is the instrumentation that makes an external kill legible
/// rather than reading as a mysterious agent crash (2026-05-27..29 incident).
///
/// `pub` for peer-test visibility (`agent_exit_attribution_test`); the arch
/// ban on inline `#[cfg(test)]` in `src/` forces the classifier out here.
/// (per spawner.md ## AgentExitAttribution)
#[derive(Debug, PartialEq, Eq)]
pub enum AgentExitAttribution {
    /// Process terminated by signal `N` (podman exit code `128 + N`). Not a
    /// spawner-initiated stop — an external kill.
    Signalled { signal: i32 },
    /// Process exited on its own with a non-signal code.
    SelfExit { code: i32 },
    /// No exit code was captured for the process.
    Unknown,
}

impl AgentExitAttribution {
    /// Classify a podman/OS exit code. `128 < c < 193` is the Unix
    /// signalled-exit range (`128 + signal`); everything else is a self-exit.
    pub fn classify(exit_code: Option<i32>) -> Self {
        match exit_code {
            Some(c) if c > 128 && c < 128 + 65 => Self::Signalled { signal: c - 128 },
            Some(c) => Self::SelfExit { code: c },
            None => Self::Unknown,
        }
    }

    /// Operator-facing verdict reason for a no-`done`-event exit.
    pub fn reason(&self) -> String {
        match self {
            Self::Signalled { signal } => format!(
                "agent killed by signal {signal} (exit {}) without done event — \
                 not a spawner-initiated stop (no wall-clock timeout, no permit \
                 violation); external kill: reaper, dev-down/redeploy sweep, \
                 OOM-killer, or manual podman stop/kill",
                128 + signal
            ),
            Self::SelfExit { code } => {
                format!("agent exited {code} without done event (self-exit, not signalled)")
            }
            Self::Unknown => "agent exited without done event (no exit code captured)".to_string(),
        }
    }
}

/// Build the team-level `Verdict` from the spawner's observed outcomes.
/// Pure function so the verdict-selection logic is unit-testable without
/// spawning a container.
///
/// `accumulated_findings` are `EventKind::Finding` payloads emitted by the
/// agent during its run. They are only attached to the output when
/// `terminal_event == Some(ReworkNeeded)`; otherwise they're dropped (the
/// agent declared a different terminal outcome and the findings are
/// informational trace data only).
fn compute_verdict(
    brief_id: &BriefId,
    timed_out: bool,
    permit_violation: Option<&str>,
    terminal_event: Option<&orchestrator_types::Event>,
    exit_code: Option<i32>,
    accumulated_findings: Vec<orchestrator_types::ReviewFinding>,
) -> Verdict {
    let (event_verdict, refusal_count, event_cause) = match terminal_event.map(|e| &e.kind) {
        Some(EventKind::Done {
            verdict,
            refusal_count,
            reason,
            ..
        }) => (
            Some(*verdict),
            *refusal_count,
            reason.as_ref().map(|r| r.cause.clone()),
        ),
        _ => (None, 0, None),
    };
    let (kind, reason) = if timed_out {
        (
            VerdictKind::Failed,
            Some("wall-clock budget exceeded".to_string()),
        )
    } else if let Some(r) = permit_violation {
        (VerdictKind::PermitViolation, Some(r.to_string()))
    } else {
        match event_verdict {
            // The `cause:` propagation below applies to ReworkNeeded too
            // (brf_work_1762_v4 RCA): outcome_processing routes a
            // ci-watcher rework by its cause (`infra_ci` /
            // `ci_runner_pending` / `ci_runner_unreachable` vs code-red);
            // dropping the cause here collapsed all of them into one
            // indistinguishable rework class.
            Some(orchestrator_types::EventVerdict::ReworkNeeded) => (
                VerdictKind::ReworkNeeded {
                    findings: accumulated_findings,
                },
                event_cause
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("cause:{c}")),
            ),
            // Propagate the Done event's reason.cause (when present) onto
            // the Verdict.reason free-text field, prefixed with `cause:`
            // for unambiguous parsing by downstream consumers. This is
            // how the daemon detects the coder's `self_review_disagreed`
            // outcome — without the propagation, the cause string is
            // dropped here and the daemon classifies the verdict as a
            // generic team failure (pre-empting the FSM's
            // CoderDisagreed → Walking{OperatorDecision} transition).
            Some(v) => (
                VerdictKind::from(v),
                event_cause
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("cause:{c}")),
            ),
            // Prefix `cause:no_done_event` so downstream routing
            // (INV-JudgeNoDoneEventRespawnOnce) can distinguish 'agent
            // died without delivering judgment' from an agent-declared
            // failure. The attribution prose follows for operator
            // legibility. (per spawner.md ## AgentExitAttribution)
            None => (
                VerdictKind::Failed,
                Some(format!(
                    "cause:no_done_event {}",
                    AgentExitAttribution::classify(exit_code).reason()
                )),
            ),
        }
    };
    let mut v = Verdict::new(brief_id.clone(), kind);
    v.refusal_count = refusal_count;
    if let Some(r) = reason {
        v.with_reason(r)
    } else {
        v
    }
}

/// Append a tool-call entry to the brief's audit stream (independent from the trace).
/// Audit is tamper-evident (append-only) and contains what was asked for, regardless
/// of whether the broker allowed it. Used by dashboards + post-hoc review.
async fn append_audit(
    conn: &mut ConnectionManager,
    brief: &BriefId,
    agent_id: &str,
    tool: &str,
    args: &serde_json::Value,
) -> Result<()> {
    let stream = brief.key_audit();
    let args_str = serde_json::to_string(args)?;
    let _: String = conn
        .xadd(
            &stream,
            "*",
            &[
                ("agent", agent_id),
                ("tool", tool),
                ("args", args_str.as_str()),
            ],
        )
        .await?;
    Ok(())
}
