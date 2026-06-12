//! Wall-clock reaper for non-terminal lifecycle states.
//!
//! Side task spawned at daemon boot. Every
//! [`REAPER_INTERVAL_SECONDS`] it scans `agentry:brief:*:state`,
//! identifies non-terminal [`BriefStateRecord`]s whose
//! `now() - record.at` has crossed the brief's `budget.max_wall_seconds`
//! (or the daemon-level [`DEFAULT_WALL_CLOCK_SECONDS`] fallback), and:
//!
//! 1. Pushes a [`BriefEvent::BudgetExhausted`] into the brief's trace
//!    stream — the per-brief lifecycle driver's
//!    [`crate::lifecycle_ports::EventSource`] picks it up and the FSM
//!    transitions to `BriefState::Failed { reason: BudgetExhausted }`.
//! 2. Best-effort `podman kill` of any container labeled
//!    `agentry.brief={id}` so the orphan stops burning tokens.
//!
//! Closes Cases 2/3/4 in `docs/forensics/orphan_pattern.md` (PRs
//! #374, #381, #382 from session 2026-05-04) where containers died
//! before their terminal `Done` event, leaving briefs frozen in a
//! non-terminal state with no recovery path.

use crate::lifecycle_ports::EventSourceError;
use async_trait::async_trait;
use orchestrator_types::lifecycle::{BriefEvent, BriefState, BriefStateRecord, Reason};
use orchestrator_types::{BriefId, Ts};
use std::time::Duration;

/// How often the reaper sweep runs. Council-locked at 30s — the
/// detection window for an orphan brief should be small relative to
/// typical brief budgets (≥10× the 5-min default).
pub const REAPER_INTERVAL_SECONDS: u64 = 30;

/// Daemon-level fallback wall-clock budget for briefs that did not
/// declare `payload.budget.max_wall_seconds`. 40 minutes — covers the
/// long tail of legacy briefs while still bounded enough that an
/// orphan does not languish for hours.
///
/// WHY 2400 (not the historical single-boot 1800): a `recon_phase`
/// coder brief boots TWO containers per attempt — a cheap, toolchain-
/// free read-only recon boot followed by the write boot (#1499 slice
/// 1500). The historical 1800s ceiling was sized for a single boot, so
/// a healthy two-pass brief could be wrongly reaped for the EXTRA recon
/// boot alone. 2400 is the single-boot 1800 plus modest headroom for
/// that extra cheap boot.
///
/// Per-attempt, NOT cumulative: reworks always re-enter recon, so every
/// attempt is again two boots. The reaper measures `now - record.at`,
/// and `record.at` resets per attempt (each `Walking` re-stamp), so this
/// ceiling bounds a single attempt's two boots — it is never summed
/// across the rework chain.
///
/// Interim raise-default. The production target is a phase-tagged
/// per-pass permit minted in `mint_permit` (`permits.md ## WorkPermit`'s
/// `max wall seconds`) — each pass's permit sized independently from a
/// dogfood recon-boot measurement, rather than a single coarse daemon
/// fallback. That refinement is deferred; this raise-default is the
/// interim until it lands so the two-pass lifecycle is not reaped.
pub const DEFAULT_WALL_CLOCK_SECONDS: u64 = 2400;

/// The trace-stream `agent` field used when the reaper pushes its
/// budget-exhaustion event. Operators grepping the stream for the
/// reaper's signal match on this exact string.
pub const REAPER_AGENT_ID: &str = "wall-clock-reaper";

/// Stale-trace probe threshold: a non-terminal brief whose trace
/// stream has been silent longer than this is considered an orphan.
/// 10 min default — long enough to absorb a slow cargo build pulse,
/// short enough to catch orphan-after-coder-commit before the 30-min
/// wall-clock fires. Do NOT shorten below 600s without forensics —
/// cargo cold builds can be quiet for 5+ min.
pub const STALE_TRACE_THRESHOLD_SECONDS: u64 = 600;

/// Container-orphan quiet window (#520): when a brief still references a
/// coder container, the container is GONE (the podman probe finds no
/// live container for its `agent_id`), AND its trace has been silent
/// longer than this, the brief is the canonical orphan — fire
/// immediately rather than waiting the 10×-longer
/// [`STALE_TRACE_THRESHOLD_SECONDS`] fallback. Short by design: a clean
/// container exit lands its terminal trace event within seconds, so a
/// one-minute quiet window is past any in-flight terminal event while
/// still firing within ~2 reaper ticks. A dead container plus a quiet
/// trace is direct evidence the coder process died, so the long
/// cargo-build grace the stale-trace threshold buys is not needed here.
pub const CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS: u64 = 60;

/// No-state-orphan threshold: a brief with a `:body` (and usually a
/// `:trace`) but NO `:state` key is swept as a residual orphan once
/// its age exceeds this — the last trace event's age, or, when the
/// brief has no trace events at all, the `:body` key's own write age.
/// A no-state body younger than this is left alone so a brief whose
/// `:body` was just written but whose `:state` has not yet been
/// projected (a live intake in flight) is never raced; 1h is far
/// longer than any intake-to-first-state latency.
pub const NO_STATE_ORPHAN_THRESHOLD_SECONDS: u64 = 3600;

/// True iff `state` is non-terminal — neither `Shipped` nor `Failed`.
/// A non-terminal brief is *in-flight*: it may still hold a project
/// permit and a live agent container, so any actor that hard-stops the
/// daemon (`dev-down`, `just redeploy`) orphans it rather than letting
/// it resume. The single source for the terminal/non-terminal partition
/// shared by [`is_orphan`] (which gates a budget on top of it) and the
/// `just redeploy` in-flight preflight (#1517), which blocks on *every*
/// non-terminal brief regardless of age.
#[must_use]
pub fn is_non_terminal(state: &BriefState) -> bool {
    !matches!(state, BriefState::Shipped | BriefState::Failed { .. })
}

/// True iff `record` is non-terminal AND `now - record.at >
/// budget_seconds`. Strict greater-than: a record exactly at the
/// budget is NOT orphan (to avoid double-fire on a freshly-stamped
/// boundary), one second over is. Terminal states (`Shipped`,
/// `Failed`) are never orphan regardless of elapsed time.
#[must_use]
pub fn is_orphan(record: &BriefStateRecord, now: Ts, budget_seconds: u64) -> bool {
    if !is_non_terminal(&record.state) {
        return false;
    }
    // #1388: a brief parked at Walking{OperatorDecision} is awaiting a captain
    // decision (the coder/reviewer disagreed and the daemon no longer
    // auto-accepts). It is intentionally blocked until the operator/Commandant
    // decides via the dashboard, NOT stuck — exempt it from the wall-clock
    // budget so the disagreement survives until decision rather than being
    // silently reaped. The stale-trace sweep (`is_trace_orphan`) exempts it for
    // the same reason.
    if matches!(
        record.state,
        BriefState::Walking {
            run_data: orchestrator_types::run_data::RunData::OperatorDecision { .. },
            ..
        }
    ) {
        return false;
    }
    let elapsed = now.signed_duration_since(record.at).num_seconds();
    if elapsed < 0 {
        return false;
    }
    (elapsed as u64) > budget_seconds
}

/// True iff `record` is non-terminal, NOT a `Walking` with
/// `RunData::OperatorDecision` (operator-gated; expected to be quiet
/// while awaiting captain decide), AND the brief's trace stream has
/// been silent longer than `threshold`. Terminal states (`Shipped`,
/// `Failed`) return false. Companion probe to [`is_orphan`] —
/// wall-clock budget elapse vs. trace-quiet are the two orphan
/// signals the reaper acts on.
#[must_use]
pub fn is_trace_orphan(record: &BriefStateRecord, trace_age_seconds: u64, threshold: u64) -> bool {
    match &record.state {
        BriefState::Shipped | BriefState::Failed { .. } => false,
        BriefState::Walking {
            run_data: orchestrator_types::run_data::RunData::OperatorDecision { .. },
            ..
        } => false,
        // #1386: a brief in Walking{PrTracking} is CI-watching — inherently
        // trace-quiet (the ci-watcher polls the forge, it does not stream
        // trace events). Reaping it on trace-silence kills a brief whose CI is
        // legitimately still pending. Exempt it like OperatorDecision; the
        // wall-clock `is_orphan` budget remains the backstop against a CI that
        // never terminates.
        BriefState::Walking {
            run_data: orchestrator_types::run_data::RunData::PrTracking { .. },
            ..
        } => false,
        _ => trace_age_seconds > threshold,
    }
}

/// The coder `agent_id` a record references, if any. Only a
/// `Walking { run_data: RunData::Coder { agent_id }, .. }` record is
/// backed by a container the reaper can probe; every other state
/// (stateless walk, operator-gated park, CI-watch poll, terminal)
/// yields `None`. Reuses `RunData::agent_id` so the extraction rule
/// stays single-sourced with the boot-time reattach path.
#[must_use]
fn agent_id_of(record: &BriefStateRecord) -> Option<&str> {
    match &record.state {
        BriefState::Walking { run_data, .. } => run_data.agent_id(),
        _ => None,
    }
}

/// The reaper's verdict on a coder container's liveness, derived from a
/// `podman ps --filter name=<container>` probe. Unlike a bare `bool`, this
/// keeps the *uncertain* case — a probe that could not be launched or
/// exited non-zero — DISTINCT from a positive "not running", because the
/// reaper SIGKILLs on "gone" and an uncertain probe is absence of evidence,
/// not evidence of absence.
///
/// Root cause of #1559: the container-orphan path SIGKILLed three live,
/// under-budget coders 5–8 min into a 1200 s budget because the probe it
/// consumed ([`crate::daemon_resume::container_alive`]) collapses *uncertain*
/// into `false` ("gone") — under the same host-load spike that was timing
/// out the projector, a flaky `podman ps` read as a dead container and the
/// reaper killed a coder that was merely trace-quiet. The boot reattach
/// probe fails the OPPOSITE way on purpose (its safe default is "do not
/// re-spawn a maybe-live container"), so the reaper MUST NOT share that
/// `bool` helper — the two consumers want opposite fail-safe directions.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ContainerLiveness {
    /// `podman ps` exited cleanly and listed the container: it is running.
    Alive,
    /// `podman ps` exited cleanly and listed nothing: the named container
    /// is not running. The ONLY verdict on which the reaper may reap.
    Gone,
    /// The probe could not establish liveness — a spawn failure, a non-zero
    /// exit, or a timeout (typical under the load spikes that also stall
    /// Redis). The reaper treats this as alive and does not reap.
    Uncertain,
}

impl ContainerLiveness {
    /// Classify a `podman ps --filter name=<c> --format {{.Names}}` probe.
    /// `spawned` is `false` when the process could not be launched at all;
    /// `exit_success` is the command's exit status; `listed` is whether the
    /// trimmed stdout named a container. Only a clean exit is authoritative
    /// — anything else is [`Uncertain`].
    ///
    /// [`Uncertain`]: ContainerLiveness::Uncertain
    #[must_use]
    pub fn from_ps_probe(spawned: bool, exit_success: bool, listed: bool) -> Self {
        match (spawned, exit_success) {
            (true, true) if listed => Self::Alive,
            (true, true) => Self::Gone,
            _ => Self::Uncertain,
        }
    }

    /// True iff the reaper may reap on this verdict — i.e. ONLY [`Gone`].
    /// [`Uncertain`] fails closed to "do not reap" so a flaky probe never
    /// converts a live, under-budget coder into a SIGKILL (#1559).
    ///
    /// [`Gone`]: ContainerLiveness::Gone
    /// [`Uncertain`]: ContainerLiveness::Uncertain
    #[must_use]
    pub fn reapable(self) -> bool {
        matches!(self, Self::Gone)
    }
}

/// True iff `record` is the canonical container-orphan signature of
/// #520: it references a coder container (`agent_id_of` is `Some`), the
/// container is positively GONE (`liveness.reapable()`), AND its trace has
/// been silent longer than `quiet_threshold`. This is the *fast* orphan
/// signal — a dead container plus a quiet trace is direct evidence the
/// coder process died, so the reaper fires without waiting the
/// 10×-longer [`STALE_TRACE_THRESHOLD_SECONDS`]. The four corners:
///
/// | container         | trace  | verdict                                           |
/// |-------------------|--------|---------------------------------------------------|
/// | alive / uncertain | active | false — healthy                                   |
/// | gone              | active | false — a terminal event may still be landing     |
/// | alive / uncertain | quiet  | false — left to the stale-trace sweep's threshold |
/// | gone              | quiet  | true  — canonical orphan                           |
///
/// An [`Uncertain`] liveness probe is NOT a reap signal (#1559): it groups
/// with `alive` here, so a coder a flaky probe merely failed to find is
/// left to the wall-clock-budget and stale-trace backstops rather than
/// SIGKILLed. Terminal states and the `OperatorDecision` / `PrTracking`
/// exemptions return false via [`is_trace_orphan`]; those states never
/// carry an `agent_id` either, so the probe is doubly inapplicable to them.
///
/// [`Uncertain`]: ContainerLiveness::Uncertain
#[must_use]
pub fn is_container_orphan(
    record: &BriefStateRecord,
    liveness: ContainerLiveness,
    trace_age_seconds: u64,
    quiet_threshold: u64,
) -> bool {
    if !liveness.reapable() {
        return false;
    }
    if agent_id_of(record).is_none() {
        return false;
    }
    is_trace_orphan(record, trace_age_seconds, quiet_threshold)
}

/// True iff a no-state orphan's last trace event is older than
/// `threshold`. Strict greater-than mirrors [`is_trace_orphan`]: a
/// trace age exactly at the threshold is NOT swept, one second over
/// is. The guard exists so a brief whose `:body` was just written but
/// whose `:state` has not yet been projected (a live intake in flight)
/// is never raced.
#[must_use]
pub fn is_no_state_orphan(trace_age_seconds: u64, threshold: u64) -> bool {
    trace_age_seconds > threshold
}

/// True iff a `:body`-without-`:state` brief is still a *live intake in
/// flight* rather than dead debris: its age has NOT yet crossed
/// `threshold`. The exact complement of [`is_no_state_orphan`] — the
/// single `threshold` ([`NO_STATE_ORPHAN_THRESHOLD_SECONDS`]) partitions
/// every no-state body into one of two disjoint sets: young → in flight
/// (a brief dispatched but not yet projected to `:state`), old → orphan
/// debris the reaper GCs. The `just redeploy` in-flight preflight (#1517)
/// blocks on the in-flight set so `dev-down` does not orphan a
/// just-dispatched brief; it must NOT block on the orphan set, or a piece
/// of un-GC'd residue would wedge every redeploy. Same strict-boundary
/// semantics as [`is_no_state_orphan`]: an age exactly at `threshold` is
/// still in flight.
#[must_use]
pub fn is_no_state_inflight(body_age_seconds: u64, threshold: u64) -> bool {
    !is_no_state_orphan(body_age_seconds, threshold)
}

/// Read port: yields every in-flight brief's latest
/// [`BriefStateRecord`] plus that brief's declared
/// `budget.max_wall_seconds`. Production scans
/// `agentry:brief:*:state` keys; tests inject deterministic fixtures.
#[async_trait]
pub trait BriefInventory: Send + Sync {
    /// Yield every brief's latest [`BriefStateRecord`]. Order is
    /// unspecified — the reaper does not depend on it. Implementations
    /// SHOULD log and skip individual malformed entries rather than
    /// fail the whole sweep.
    async fn list_state_records(&mut self) -> Result<Vec<BriefStateRecord>, EventSourceError>;

    /// Read `payload.budget.max_wall_seconds` from the brief's body
    /// key. Returns `Ok(None)` when the brief has no body, no budget,
    /// or the budget field is absent — caller falls back to
    /// [`DEFAULT_WALL_CLOCK_SECONDS`].
    async fn read_max_wall_seconds(
        &mut self,
        brief_id: &BriefId,
    ) -> Result<Option<u64>, EventSourceError>;

    /// Read the age (in seconds) of the most recent entry on the
    /// brief's trace stream `agentry:brief:<id>:trace`. The production
    /// adapter reads the last XID timestamp via `XINFO STREAM`'s
    /// `last-generated-id` field and subtracts from `now`. Returns
    /// `Ok(None)` when the trace stream is empty or absent — the
    /// caller treats `None` as not-orphan (a brief with no trace yet
    /// is brand new, not stuck).
    async fn last_trace_event_age(
        &mut self,
        brief_id: &BriefId,
        now: Ts,
    ) -> Result<Option<u64>, EventSourceError>;

    /// Read the age (in seconds) of the brief's `:body` key — the
    /// independent write-age signal the no-state-orphan sweep falls
    /// back to when a brief has no trace events at all. The production
    /// adapter reads `submitted_at` from the body JSON and subtracts
    /// from `now`. Returns `Ok(None)` when the body is missing,
    /// malformed, or carries no timestamp — with no age signal the
    /// caller has no proof the body is old and leaves it alone rather
    /// than racing a live intake in flight.
    async fn body_age_seconds(
        &mut self,
        brief_id: &BriefId,
        now: Ts,
    ) -> Result<Option<u64>, EventSourceError>;

    /// Yield the ids of briefs whose `:body` key exists but whose
    /// `:state` key does NOT — the submit-before-daemon-death residue
    /// the state-based sweep ([`list_state_records`]) never sees.
    /// Production SCAN-pages `agentry:brief:*:body` and filters to
    /// those with no `agentry:brief:<id>:state`.
    ///
    /// [`list_state_records`]: BriefInventory::list_state_records
    async fn list_no_state_orphan_ids(&mut self) -> Result<Vec<BriefId>, EventSourceError>;

    /// Age (in seconds) of the no-state orphan as OBSERVED by the reaper
    /// itself — the clock the no-state sweep gates on. The production
    /// adapter `SET NX`es a server-side first-seen stamp
    /// (`agentry:brief:<id>:reaper_first_seen`) on first sighting and
    /// ages from that, so the clock starts at zero when the reaper first
    /// observes the body and can never be forged by a client-supplied
    /// `submitted_at` stamp or inherited from a stale trace stream — the
    /// two false-kill clocks of #1964. Returns `Ok(Some(0))` on the
    /// sighting that writes the stamp; `Ok(None)` only when the stored
    /// stamp is unreadable (no proof of age — caller leaves the body
    /// alone).
    ///
    /// Default impl preserves the pre-#1964 signals (trace age, else
    /// body age) so test doubles that model those continue to exercise
    /// the sweep without modelling the stamp key
    /// (same pattern as [`throttled_seconds`]).
    ///
    /// [`throttled_seconds`]: BriefInventory::throttled_seconds
    async fn observed_no_state_age(
        &mut self,
        brief_id: &BriefId,
        now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        match self.last_trace_event_age(brief_id, now).await? {
            Some(a) => Ok(Some(a)),
            None => self.body_age_seconds(brief_id, now).await,
        }
    }

    /// Read the total seconds the brief spent throttled since `since`
    /// (the current attempt's `record.at`) by scanning throughput-throttle
    /// trace events on `agentry:brief:{id}:trace`. Windows OPEN at events
    /// signalling rejection (`status` or `overageStatus` = `rejected`),
    /// CLOSE at the first subsequent `allowed` signal, and are bounded
    /// above by the window's `resetsAt` timestamp so no brief is immortal.
    ///
    /// Fail direction: errors return `Ok(0)` via the default, degrading
    /// to today's contention-blind behaviour rather than blocking the
    /// reap backstop. The production `RedisInventory` overrides with an
    /// XRANGE scan; test doubles that do not model throttle events use
    /// this default and behave as before
    /// (INV-brief_lifecycle-throttle-discount).
    async fn throttled_seconds(
        &mut self,
        brief_id: &BriefId,
        since: Ts,
        now: Ts,
    ) -> Result<u64, EventSourceError> {
        let _ = (brief_id, since, now);
        Ok(0)
    }

    /// Read whether the brief's terminal verdict flag is set --
    /// agentry:brief:<id>:verdict_emitted. The flag is set by
    /// lifecycle_driver once a terminal verdict is emitted; it is the
    /// canonical idempotency anchor for done. The reaper consults it as
    /// a fallback when defect 1 of #969 races a terminal state back to
    /// walking. Default impl returns Ok(false) so test mocks that do not
    /// model the flag continue compiling; the production RedisInventory
    /// overrides with a real EXISTS check.
    async fn verdict_emitted(&mut self, brief_id: &BriefId) -> Result<bool, EventSourceError> {
        let _ = brief_id;
        Ok(false)
    }

    /// Probe the [`ContainerLiveness`] of the container backing `agent_id`.
    /// The production adapter shells `podman ps --filter name=<container>`
    /// and classifies the result with [`ContainerLiveness::from_ps_probe`],
    /// so a clean "not running" is [`ContainerLiveness::Gone`] but a flaky
    /// or errored probe is [`ContainerLiveness::Uncertain`] (NOT reapable) —
    /// unlike the boot-reattach probe (`daemon_resume::container_alive`),
    /// which fails the opposite way on purpose (#1559). Default impl returns
    /// [`ContainerLiveness::Alive`] so test mocks that do not model
    /// containers never trigger the container-orphan sweep — only the
    /// production `RedisInventory` and opt-in tests override it.
    async fn container_liveness(
        &mut self,
        agent_id: &str,
    ) -> Result<ContainerLiveness, EventSourceError> {
        let _ = agent_id;
        Ok(ContainerLiveness::Alive)
    }
}

/// Write port: side-effects the reaper invokes once it has classified
/// a brief as orphan. The two effects are decoupled: trace-stream push
/// is correctness-critical (drives the FSM), `podman kill` is
/// best-effort (stops the runaway container).
#[async_trait]
pub trait ReaperSink: Send + Sync {
    /// Push `event` into the brief's trace stream. The per-brief
    /// lifecycle driver's [`crate::lifecycle_ports::EventSource`] picks it
    /// up and runs `handle()` to transition the FSM.
    async fn push_event(
        &mut self,
        brief_id: &BriefId,
        event: &BriefEvent,
    ) -> Result<(), EventSourceError>;

    /// Best-effort: kill any running podman containers labeled
    /// `agentry.brief={id}`. Implementations log on failure but never
    /// propagate — the FSM transition above is the source of truth,
    /// the container kill just stops the token burn faster.
    async fn kill_containers(&mut self, brief_id: &BriefId);

    /// Remove a no-state orphan's residual redis keys: `:body`,
    /// `:trace`, and `:state_log`. Best-effort like
    /// [`kill_containers`] — these keys have no live FSM behind them,
    /// so a delete failure just leaves the residue for the next sweep.
    ///
    /// [`kill_containers`]: ReaperSink::kill_containers
    async fn delete_orphan_keys(&mut self, brief_id: &BriefId);

    /// Write the brief's `:state` directly as terminal `Failed { reason }`,
    /// INDEPENDENT of `projector_task` liveness, and SETNX-gate the terminal
    /// verdict.
    ///
    /// Closes the wall-clock-orphan stall family (#1261 root cause / #1313
    /// live repro): the `projector_task` dies on non-transient Redis errors
    /// after its retry budget and is never respawned, so a reaper that only
    /// XADDs `BudgetExhausted` to the trace stream lands the event on a stream
    /// nobody reads — the brief stays `Walking` forever, holds its project
    /// permit, and cascades to intake stall (#1298). The production override
    /// reconciles with the legacy `projector_task` path via the projector's
    /// Lua `TERMINAL_GUARD`: whichever writer lands first wins, the second is
    /// rejected idempotently.
    ///
    /// Default impl is a no-op so in-memory test sinks keep compiling without
    /// modification — only the production `RedisReaperSink` overrides. The
    /// override swallows errors (logged WARN): the trace XADD that follows
    /// this call in `process_record` remains as the legacy signaling channel.
    async fn terminate_orphan(&mut self, brief_id: &BriefId, reason: Reason) {
        let _ = (brief_id, reason);
    }
}

// Forward `BriefInventory` from `Box<dyn BriefInventory + Send + Sync>`
// to its inner so the composition root can hand the reaper a
// trait-object bundle (RFC v4 step 3 trait-generification). Without
// this, `Box<dyn BriefInventory + ...>` would not satisfy
// `I: BriefInventory + 'static` on `run`'s generic bound.
#[async_trait]
impl<T: BriefInventory + ?Sized + Send> BriefInventory for Box<T> {
    async fn list_state_records(&mut self) -> Result<Vec<BriefStateRecord>, EventSourceError> {
        (**self).list_state_records().await
    }
    async fn read_max_wall_seconds(
        &mut self,
        brief_id: &BriefId,
    ) -> Result<Option<u64>, EventSourceError> {
        (**self).read_max_wall_seconds(brief_id).await
    }
    async fn last_trace_event_age(
        &mut self,
        brief_id: &BriefId,
        now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        (**self).last_trace_event_age(brief_id, now).await
    }
    async fn body_age_seconds(
        &mut self,
        brief_id: &BriefId,
        now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        (**self).body_age_seconds(brief_id, now).await
    }
    async fn list_no_state_orphan_ids(&mut self) -> Result<Vec<BriefId>, EventSourceError> {
        (**self).list_no_state_orphan_ids().await
    }
    async fn observed_no_state_age(
        &mut self,
        brief_id: &BriefId,
        now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        (**self).observed_no_state_age(brief_id, now).await
    }
    async fn throttled_seconds(
        &mut self,
        brief_id: &BriefId,
        since: Ts,
        now: Ts,
    ) -> Result<u64, EventSourceError> {
        (**self).throttled_seconds(brief_id, since, now).await
    }
    async fn verdict_emitted(&mut self, brief_id: &BriefId) -> Result<bool, EventSourceError> {
        (**self).verdict_emitted(brief_id).await
    }
    async fn container_liveness(
        &mut self,
        agent_id: &str,
    ) -> Result<ContainerLiveness, EventSourceError> {
        (**self).container_liveness(agent_id).await
    }
}

// Same forwarding for ReaperSink. Required so `Box<dyn ReaperSink +
// Send + Sync>` from the composition root satisfies `S: ReaperSink +
// 'static` on `run`'s bound.
#[async_trait]
impl<T: ReaperSink + ?Sized + Send> ReaperSink for Box<T> {
    async fn push_event(
        &mut self,
        brief_id: &BriefId,
        event: &BriefEvent,
    ) -> Result<(), EventSourceError> {
        (**self).push_event(brief_id, event).await
    }
    async fn kill_containers(&mut self, brief_id: &BriefId) {
        (**self).kill_containers(brief_id).await
    }
    async fn delete_orphan_keys(&mut self, brief_id: &BriefId) {
        (**self).delete_orphan_keys(brief_id).await
    }
    async fn terminate_orphan(&mut self, brief_id: &BriefId, reason: Reason) {
        (**self).terminate_orphan(brief_id, reason).await
    }
}

/// Spawn-friendly entry point: tick every `interval` and never
/// returns. Errors from individual sweeps are logged at WARN —
/// the next tick re-runs the scan from scratch, so a transient
/// Redis hiccup doesn't lose orphans.
pub async fn run<I, S>(
    mut inventory: I,
    mut sink: S,
    default_budget_seconds: u64,
    interval: Duration,
) where
    I: BriefInventory + 'static,
    S: ReaperSink + 'static,
{
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tracing::info!(
        interval_secs = interval.as_secs(),
        default_budget_secs = default_budget_seconds,
        "wall-clock reaper started"
    );
    loop {
        ticker.tick().await;
        let started = std::time::Instant::now();
        let outcome = tick(
            &mut inventory,
            &mut sink,
            default_budget_seconds,
            orchestrator_types::now(),
        )
        .await;
        let duration_ms = started.elapsed().as_millis() as u64;
        match outcome {
            Ok(reaped) => {
                if reaped > 0 {
                    tracing::info!(reaped, "reaper tick: orphan briefs reaped");
                }
                // Per-tick heartbeat (debug): a slow or starved reaper
                // is otherwise silent on a zero-reap tick. `duration_ms`
                // surfaces client-side serialization behind blocking
                // XREAD readers; gated to debug so it never spams info.
                tracing::debug!(
                    reaped,
                    duration_ms,
                    interval_secs = interval.as_secs(),
                    "reaper tick complete"
                );
            }
            Err(e) => {
                tracing::warn!(error = %e, "reaper tick failed; will retry next interval");
            }
        }
    }
}

/// One reaper sweep. Pure on `(inventory, sink, budget, now)` —
/// extracted from [`run`] so tests can drive the loop deterministically
/// without spinning up a real `tokio::time::interval`. Returns the
/// count of orphans reaped this sweep.
pub async fn tick<I, S>(
    inventory: &mut I,
    sink: &mut S,
    default_budget_seconds: u64,
    now: Ts,
) -> Result<usize, EventSourceError>
where
    I: BriefInventory,
    S: ReaperSink,
{
    let records = inventory.list_state_records().await?;
    let mut reaped = 0usize;
    for record in records {
        if process_record(inventory, sink, default_budget_seconds, now, &record).await? {
            reaped += 1;
        }
    }
    reaped +=
        reap_no_state_orphans(inventory, sink, now, NO_STATE_ORPHAN_THRESHOLD_SECONDS).await?;
    Ok(reaped)
}

/// Finalize one orphaned brief: write its terminal `:state`, push its
/// terminal event, and kill its containers — the single source of the
/// sequence the three orphan branches in `process_record` would
/// otherwise duplicate (per `spawner.md` INV-spawner-kill-best-effort).
/// Always returns `Ok(true)` so the call site can propagate the
/// "reaped" signal without re-stating the return value.
async fn finalize_orphan<S>(sink: &mut S, brief_id: &BriefId) -> Result<bool, EventSourceError>
where
    S: ReaperSink,
{
    // Direct :state write FIRST — independent of projector_task liveness.
    // The trace XADD below is retained for audit and for the legacy
    // projector_task path (the projector's Lua TERMINAL_GUARD rejects the
    // second writer). Closes #1261 root cause / #1313 live repro.
    sink.terminate_orphan(brief_id, Reason::BudgetExhausted)
        .await;
    sink.push_event(brief_id, &BriefEvent::BudgetExhausted)
        .await?;
    sink.kill_containers(brief_id).await;
    Ok(true)
}

/// Container-orphan probe (#520): fast orphan signal checked before the
/// 10×-longer stale-trace path. Returns `Ok(true)` and calls
/// [`finalize_orphan`] when the record references a coder container that
/// is positively GONE and whose trace has been silent past
/// `CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS`. Returns `Ok(false)`
/// (no reap) when: the record has no coder `agent_id`, the trace is not
/// yet quiet enough, or the container-liveness probe is `Uncertain`
/// (#1559). Extracted from [`process_record`] to keep that function below
/// the complexity wall.
async fn check_container_orphan_and_reap<I, S>(
    inventory: &mut I,
    sink: &mut S,
    record: &BriefStateRecord,
    age: u64,
) -> Result<bool, EventSourceError>
where
    I: BriefInventory,
    S: ReaperSink,
{
    let Some(agent_id) = agent_id_of(record) else {
        return Ok(false);
    };
    if age <= CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS {
        return Ok(false);
    }
    let liveness = inventory.container_liveness(agent_id).await?;
    if is_container_orphan(
        record,
        liveness,
        age,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
    ) {
        tracing::warn!(
            kind = "container_orphan",
            brief = %record.brief_id.0,
            agent = %agent_id,
            trace_age_seconds = age,
            quiet_threshold_seconds = CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
            state = ?record.state,
            "container reaper: coder container gone + trace quiet — writing terminal :state + pushing BudgetExhausted"
        );
        return finalize_orphan(sink, &record.brief_id).await;
    }
    Ok(false)
}

/// Process one `BriefStateRecord` in the per-tick reap sweep.
/// Returns `Ok(true)` when the record was reaped (BudgetExhausted
/// pushed + containers killed), `Ok(false)` when the record was
/// healthy or already-terminal (verdict_emitted flag set). Extracted
/// from `tick` so the outer loop stays under the cognitive-complexity
/// budget per issue #1035; the four early-exit gates (verdict-emitted,
/// wall-clock-orphan, container-orphan, stale-trace-orphan) compress
/// here into a flat sequence of `if … return` instead of nested
/// branches.
///
/// Short-circuit on first reaping: a record that triggers the
/// wall-clock orphan path does NOT also fall through the container- or
/// stale-trace paths in the same sweep (matches pre-extraction behavior —
/// the `continue` after `BudgetExhausted` skipped the trace-age check).
/// The container-orphan probe (#520) sits between wall-clock and
/// stale-trace: it is a faster signal than stale-trace (short quiet
/// window once the container is confirmed gone) but the wall-clock
/// budget still takes precedence.
async fn process_record<I, S>(
    inventory: &mut I,
    sink: &mut S,
    default_budget_seconds: u64,
    now: Ts,
    record: &BriefStateRecord,
) -> Result<bool, EventSourceError>
where
    I: BriefInventory,
    S: ReaperSink,
{
    if inventory.verdict_emitted(&record.brief_id).await? {
        tracing::debug!(
            brief = %record.brief_id.0,
            state = ?record.state,
            "reaper: skip -- verdict_emitted flag already set"
        );
        return Ok(false);
    }
    let budget = inventory
        .read_max_wall_seconds(&record.brief_id)
        .await?
        .unwrap_or(default_budget_seconds);
    // INV-brief_lifecycle-throttle-discount: price effective elapsed (wall
    // elapsed minus throttled seconds) against the budget. On any read error
    // the discount falls back to zero, degrading to contention-blind behaviour
    // rather than blocking the reap backstop.
    let throttle_discount = inventory
        .throttled_seconds(&record.brief_id, record.at, now)
        .await
        .unwrap_or(0);
    let effective_budget = budget.saturating_add(throttle_discount);
    if is_orphan(record, now, effective_budget) {
        tracing::warn!(
            kind = "wall_clock_orphan",
            brief = %record.brief_id.0,
            budget_seconds = budget,
            throttle_discount_seconds = throttle_discount,
            effective_budget_seconds = effective_budget,
            state = ?record.state,
            "wall-clock reaper: brief exceeded budget — writing terminal :state + pushing BudgetExhausted"
        );
        return finalize_orphan(sink, &record.brief_id).await;
    }
    let Some(age) = inventory
        .last_trace_event_age(&record.brief_id, now)
        .await?
    else {
        return Ok(false);
    };
    if check_container_orphan_and_reap(inventory, sink, record, age).await? {
        return Ok(true);
    }
    if !is_trace_orphan(record, age, STALE_TRACE_THRESHOLD_SECONDS) {
        return Ok(false);
    }
    tracing::warn!(
        kind = "stale_trace_orphan",
        brief = %record.brief_id.0,
        trace_age_seconds = age,
        threshold_seconds = STALE_TRACE_THRESHOLD_SECONDS,
        state = ?record.state,
        "stale-trace reaper: brief trace silent past threshold — writing terminal :state + pushing BudgetExhausted"
    );
    finalize_orphan(sink, &record.brief_id).await
}

/// Third sweep: no-state orphans. Briefs with a `:body` (and usually a
/// `:trace`) but NO `:state` — submit-before-daemon-death residue that
/// never reached `cleanup_brief_at` and is invisible to both the
/// state-based sweep in [`tick`] and the boot resume scan. For each id
/// from [`BriefInventory::list_no_state_orphan_ids`], computes an age
/// signal — the last trace-event age, or, when the brief has no trace
/// events at all, the `:body` key's own write age
/// ([`BriefInventory::body_age_seconds`]) — and deletes the residual
/// keys only once that age exceeds `threshold` (gated by
/// [`is_no_state_orphan`]). The body-age fallback is what keeps a
/// freshly written `:body` still in flight — a live intake whose
/// `:state` has not yet been projected — from being raced on the
/// no-trace path. A brief with no age signal at all (no trace, no
/// readable body timestamp) is left for a later sweep. Returns the
/// count swept.
pub async fn reap_no_state_orphans<I, S>(
    inventory: &mut I,
    sink: &mut S,
    now: Ts,
    threshold: u64,
) -> Result<usize, EventSourceError>
where
    I: BriefInventory,
    S: ReaperSink,
{
    let ids = inventory.list_no_state_orphan_ids().await?;
    let mut reaped = 0usize;
    for id in ids {
        // Age from the reaper's OWN first-sighting clock
        // ([`BriefInventory::observed_no_state_age`]): the production
        // adapter stamps `:reaper_first_seen` SET NX and ages from it,
        // so neither a stale client `submitted_at` nor an inherited
        // trace stream can age a body it has not actually observed
        // unstated for the full threshold window (#1964).
        let age = inventory.observed_no_state_age(&id, now).await?;
        // Reap only once a real observed age exceeds the threshold;
        // with no age signal at all there is no proof the body is old,
        // so it is skipped.
        if age.is_some_and(|a| is_no_state_orphan(a, threshold)) {
            tracing::warn!(
                kind = "no_state_orphan",
                brief = %id.0,
                trace_age_seconds = age.unwrap_or(0),
                threshold_seconds = threshold,
                "no-state-orphan reaper: brief has :body but no :state — deleting residual keys"
            );
            sink.delete_orphan_keys(&id).await;
            reaped += 1;
        }
    }
    Ok(reaped)
}
