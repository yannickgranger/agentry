//! `just redeploy` in-flight preflight (#1517).
//!
//! Three slices:
//! 1. `is_non_terminal` — the terminal/non-terminal partition shared by the
//!    reaper's `is_orphan` and the redeploy preflight.
//! 2. `is_no_state_inflight` — the freshness complement of
//!    `is_no_state_orphan`: a `:body`-without-`:state` brief still in flight
//!    (young) blocks redeploy; an old one is debris the reaper GCs.
//! 3. `scan_inflight` — end-to-end classification over a mock inventory,
//!    including the orphan-class gap this issue closes: a brief with a
//!    `:body` but no `:state` (dispatched, not yet projected) MUST count as
//!    in-flight so `just redeploy` does not orphan it.

use std::collections::HashMap;

use async_trait::async_trait;
use orchestrator_runtime::lifecycle_ports::EventSourceError;
use orchestrator_runtime::reaper_ports::{
    is_no_state_inflight, is_no_state_orphan, is_non_terminal, BriefInventory,
    NO_STATE_ORPHAN_THRESHOLD_SECONDS,
};
use orchestrator_runtime::redeploy_preflight::{
    connect_or_degrade, scan_inflight, InflightBrief, InflightReason, INFLIGHT_CONNECT_BOUND,
};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::{now, BriefId, Ts};

// ---------------------------------------------------------------------------
// is_non_terminal — terminal/non-terminal partition
// ---------------------------------------------------------------------------

#[test]
fn shipped_is_terminal() {
    assert!(!is_non_terminal(&BriefState::Shipped));
}

#[test]
fn failed_is_terminal() {
    assert!(!is_non_terminal(&BriefState::Failed {
        reason: Reason::BudgetExhausted
    }));
}

#[test]
fn submitted_is_non_terminal() {
    // A brief accepted at intake but not yet walked is in-flight: dev-down
    // would orphan it just like a Walking brief.
    assert!(is_non_terminal(&BriefState::Submitted));
}

// ---------------------------------------------------------------------------
// is_no_state_inflight — freshness complement of is_no_state_orphan
// ---------------------------------------------------------------------------

#[test]
fn fresh_no_state_body_is_inflight() {
    // Just-dispatched body, zero age — the live-intake race this issue is about.
    assert!(is_no_state_inflight(0, NO_STATE_ORPHAN_THRESHOLD_SECONDS));
}

#[test]
fn no_state_body_at_threshold_is_still_inflight() {
    // Boundary: an age exactly at the threshold is NOT yet a no-state orphan
    // (is_no_state_orphan is strict greater-than), so it still blocks redeploy.
    let t = NO_STATE_ORPHAN_THRESHOLD_SECONDS;
    assert!(!is_no_state_orphan(t, t));
    assert!(is_no_state_inflight(t, t));
}

#[test]
fn old_no_state_body_is_not_inflight() {
    // One second past the threshold: debris the reaper GCs, NOT in-flight.
    let t = NO_STATE_ORPHAN_THRESHOLD_SECONDS;
    assert!(is_no_state_orphan(t + 1, t));
    assert!(!is_no_state_inflight(t + 1, t));
}

#[test]
fn is_no_state_inflight_is_exact_complement_of_orphan() {
    let t = NO_STATE_ORPHAN_THRESHOLD_SECONDS;
    for age in [0u64, 1, 100, t - 1, t, t + 1, t * 2] {
        assert_eq!(
            is_no_state_inflight(age, t),
            !is_no_state_orphan(age, t),
            "age={age} must be the exact complement"
        );
    }
}

// ---------------------------------------------------------------------------
// scan_inflight — end-to-end over a mock inventory
// ---------------------------------------------------------------------------

/// Minimal in-memory [`BriefInventory`] driving `scan_inflight`. Only the
/// three reads `scan_inflight` consults carry fixtures; the budget/trace
/// reads are inert (the preflight does not consult them).
#[derive(Default)]
struct FakeInventory {
    records: Vec<BriefStateRecord>,
    no_state_ids: Vec<String>,
    body_ages: HashMap<String, u64>,
}

#[async_trait]
impl BriefInventory for FakeInventory {
    async fn list_state_records(&mut self) -> Result<Vec<BriefStateRecord>, EventSourceError> {
        Ok(self.records.clone())
    }

    async fn read_max_wall_seconds(
        &mut self,
        _brief_id: &BriefId,
    ) -> Result<Option<u64>, EventSourceError> {
        Ok(None)
    }

    async fn last_trace_event_age(
        &mut self,
        _brief_id: &BriefId,
        _now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        Ok(None)
    }

    async fn body_age_seconds(
        &mut self,
        brief_id: &BriefId,
        _now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        Ok(self.body_ages.get(&brief_id.0).copied())
    }

    async fn list_no_state_orphan_ids(&mut self) -> Result<Vec<BriefId>, EventSourceError> {
        Ok(self.no_state_ids.iter().cloned().map(BriefId).collect())
    }
}

fn record(id: &str, state: BriefState) -> BriefStateRecord {
    BriefStateRecord {
        brief_id: BriefId(id.to_string()),
        state,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    }
}

#[tokio::test]
async fn empty_fleet_has_no_inflight() {
    let mut inv = FakeInventory::default();
    let got = scan_inflight(&mut inv, now(), NO_STATE_ORPHAN_THRESHOLD_SECONDS)
        .await
        .expect("scan");
    assert!(got.is_empty());
}

#[tokio::test]
async fn non_terminal_state_is_inflight() {
    let mut inv = FakeInventory {
        records: vec![record("brf_walking", BriefState::Submitted)],
        ..Default::default()
    };
    let got = scan_inflight(&mut inv, now(), NO_STATE_ORPHAN_THRESHOLD_SECONDS)
        .await
        .expect("scan");
    assert_eq!(
        got,
        vec![InflightBrief {
            brief_id: BriefId("brf_walking".into()),
            reason: InflightReason::NonTerminalState,
        }]
    );
}

#[tokio::test]
async fn terminal_states_are_not_inflight() {
    let mut inv = FakeInventory {
        records: vec![
            record("brf_shipped", BriefState::Shipped),
            record(
                "brf_failed",
                BriefState::Failed {
                    reason: Reason::BudgetExhausted,
                },
            ),
        ],
        ..Default::default()
    };
    let got = scan_inflight(&mut inv, now(), NO_STATE_ORPHAN_THRESHOLD_SECONDS)
        .await
        .expect("scan");
    assert!(got.is_empty(), "terminal briefs must not block redeploy");
}

#[tokio::test]
async fn fresh_body_without_state_is_inflight() {
    // THE #1517 case: a brief dispatched (`:body` written) but whose first
    // FSM projection has not landed (`:state` absent). The old `:state`-only
    // KEYS scan counted this as 0 in-flight and orphaned it on dev-down.
    let mut inv = FakeInventory {
        no_state_ids: vec!["brf_just_dispatched".into()],
        body_ages: HashMap::from([("brf_just_dispatched".into(), 5)]),
        ..Default::default()
    };
    let got = scan_inflight(&mut inv, now(), NO_STATE_ORPHAN_THRESHOLD_SECONDS)
        .await
        .expect("scan");
    assert_eq!(
        got,
        vec![InflightBrief {
            brief_id: BriefId("brf_just_dispatched".into()),
            reason: InflightReason::FreshNoState,
        }]
    );
}

#[tokio::test]
async fn old_body_without_state_is_not_inflight() {
    // Long-dead intake debris: the reaper's GC target, NOT a live intake.
    // Must not wedge redeploy forever.
    let mut inv = FakeInventory {
        no_state_ids: vec!["brf_debris".into()],
        body_ages: HashMap::from([("brf_debris".into(), NO_STATE_ORPHAN_THRESHOLD_SECONDS + 60)]),
        ..Default::default()
    };
    let got = scan_inflight(&mut inv, now(), NO_STATE_ORPHAN_THRESHOLD_SECONDS)
        .await
        .expect("scan");
    assert!(
        got.is_empty(),
        "old no-state debris must not block redeploy"
    );
}

#[tokio::test]
async fn body_without_state_and_without_age_signal_is_not_inflight() {
    // No readable `submitted_at` (malformed/legacy body): cannot prove it is a
    // live intake, and a normal submitted brief always carries submitted_at —
    // so it does not block (avoids a permanent redeploy wedge on un-ageable
    // residue the reaper also leaves alone).
    let mut inv = FakeInventory {
        no_state_ids: vec!["brf_no_age".into()],
        body_ages: HashMap::new(), // age lookup returns None
        ..Default::default()
    };
    let got = scan_inflight(&mut inv, now(), NO_STATE_ORPHAN_THRESHOLD_SECONDS)
        .await
        .expect("scan");
    assert!(got.is_empty());
}

#[tokio::test]
async fn mixed_fleet_reports_only_the_inflight_briefs() {
    let mut inv = FakeInventory {
        records: vec![
            record("brf_live", BriefState::Submitted),
            record("brf_shipped", BriefState::Shipped),
            record(
                "brf_failed",
                BriefState::Failed {
                    reason: Reason::BudgetExhausted,
                },
            ),
        ],
        no_state_ids: vec!["brf_fresh".into(), "brf_debris".into()],
        body_ages: HashMap::from([
            ("brf_fresh".into(), 3),
            ("brf_debris".into(), NO_STATE_ORPHAN_THRESHOLD_SECONDS + 1),
        ]),
    };
    let got = scan_inflight(&mut inv, now(), NO_STATE_ORPHAN_THRESHOLD_SECONDS)
        .await
        .expect("scan");
    assert_eq!(
        got,
        vec![
            InflightBrief {
                brief_id: BriefId("brf_live".into()),
                reason: InflightReason::NonTerminalState,
            },
            InflightBrief {
                brief_id: BriefId("brf_fresh".into()),
                reason: InflightReason::FreshNoState,
            },
        ]
    );
}

// ---------------------------------------------------------------------------
// connect_or_degrade — the bounded in-flight connect (#1609). Tested against a
// never-completing future: no redis, no connection string (no hardcoded-redis-
// url fence), no sleep, no subprocess. The bound itself is what we assert.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn connect_or_degrade_returns_none_when_the_connect_never_completes() {
    let bound = std::time::Duration::from_millis(80);
    let started = std::time::Instant::now();
    // A connect future that never resolves models an unreachable state redis
    // whose ConnectionManager retry loop would otherwise block `just redeploy`
    // forever; the bound must convert that into a fast `None` (degraded).
    let out: Option<()> = connect_or_degrade(bound, std::future::pending::<Result<(), ()>>()).await;
    assert!(
        out.is_none(),
        "an unresponsive connect must degrade to None"
    );
    assert!(
        started.elapsed() < bound * 5,
        "must fail fast within the bound, not hang"
    );
}

#[tokio::test]
async fn connect_or_degrade_returns_some_on_a_successful_connect() {
    let out: Option<u8> = connect_or_degrade(
        std::time::Duration::from_secs(1),
        std::future::ready(Ok::<u8, ()>(7)),
    )
    .await;
    assert_eq!(
        out,
        Some(7),
        "a connect that completes Ok must pass through"
    );
}

#[tokio::test]
async fn connect_or_degrade_returns_none_on_a_connect_error() {
    let out: Option<u8> = connect_or_degrade(
        std::time::Duration::from_secs(1),
        std::future::ready(Err::<u8, ()>(())),
    )
    .await;
    assert!(
        out.is_none(),
        "a connect error degrades to None like a timeout"
    );
}

#[test]
fn inflight_connect_bound_is_a_few_seconds() {
    // Long enough for a momentarily-slow reachable redis, short enough to fail
    // fast when unreachable — pinned so a future edit can't silently unbound it.
    assert!(INFLIGHT_CONNECT_BOUND >= std::time::Duration::from_secs(1));
    assert!(INFLIGHT_CONNECT_BOUND <= std::time::Duration::from_secs(15));
}
