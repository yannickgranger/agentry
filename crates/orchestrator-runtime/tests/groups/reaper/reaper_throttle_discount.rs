//! Regression coverage for the throttle-discount semantics of the wall-clock
//! orphan predicate (INV-brief_lifecycle-throttle-discount).
//!
//! All tests drive `reaper::tick` through a `ThrottleMockInventory` whose
//! `throttled_seconds` method returns a configured discount value. This
//! exercises the semantic contract (process_record prices effective elapsed
//! = elapsed − discount against the budget) without touching Redis.
//!
//! Covered cases per spec `brief_lifecycle.md #### Throttle-aware wall-clock
//! accrual`:
//!   1. Discount prevents reap when effective elapsed is under budget.
//!   2. Brief still reaped when elapsed exceeds budget + discount.
//!   3. Boundary: elapsed == budget + discount is NOT orphan (strict >).
//!   4. Reader error → zero discount → brief reaped at raw budget.
//!   5. Stale-trace probe unaffected by throttle discount.
//!   6. Container-orphan probe unaffected by throttle discount.
//!   7. Attempt scoping: `throttled_seconds` is called with `since = record.at`.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::TimeZone;
use orchestrator_runtime::lifecycle_ports::EventSourceError;
use orchestrator_runtime::reaper_ports::{
    self as reaper, BriefInventory, ContainerLiveness, ReaperSink, DEFAULT_WALL_CLOCK_SECONDS,
};
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, BriefStateRecord, Reason, RetryBudget,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{BriefId, Ts};
use tokio::sync::Mutex;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn ts(secs: i64) -> Ts {
    match chrono::Utc.timestamp_opt(secs, 0) {
        chrono::LocalResult::Single(t) => t,
        _ => panic!("invalid timestamp: {secs}"),
    }
}

fn fresh_retry() -> RetryBudget {
    RetryBudget {
        attempt: 1,
        max: orchestrator_types::lifecycle::DEFAULT_ATTEMPT_CAP,
    }
}

fn walking_coder(agent: &str) -> BriefState {
    BriefState::Walking {
        node_id: NodeId("coder-claude-agentry".into()),
        evidence: std::collections::BTreeMap::new(),
        run_data: RunData::Coder {
            agent_id: agent.into(),
        },
        retry: fresh_retry(),
        prior_round_findings: vec![],
        waived_findings: vec![],
    }
}

fn record(id: &str, state: BriefState, at_secs: i64) -> BriefStateRecord {
    BriefStateRecord {
        brief_id: BriefId(id.to_string()),
        state,
        parent_brief_id: None,
        composition_role: None,
        at: ts(at_secs),
    }
}

// ---------------------------------------------------------------------------
// ThrottleMockInventory
// ---------------------------------------------------------------------------

/// Mock that allows per-brief throttle-discount control. A discount of
/// `None` means the method returns `Err(...)` (reader-error simulation).
/// Captures (brief_id, since) pairs for attempt-scoping assertions.
#[derive(Default)]
struct ThrottleMockInventory {
    records: Vec<BriefStateRecord>,
    budgets: HashMap<String, u64>,
    trace_ages: HashMap<String, u64>,
    body_ages: HashMap<String, u64>,
    no_state_orphan_ids: Vec<String>,
    containers_alive: HashMap<String, bool>,
    /// `Some(n)` → return Ok(n); `None` → return Err (reader error)
    throttle_discounts: HashMap<String, Option<u64>>,
    /// Collects every (brief_id, since) call for attempt-scoping assertions.
    throttle_calls: Arc<Mutex<Vec<(BriefId, Ts)>>>,
}

#[async_trait]
impl BriefInventory for ThrottleMockInventory {
    async fn list_state_records(&mut self) -> Result<Vec<BriefStateRecord>, EventSourceError> {
        Ok(self.records.clone())
    }

    async fn read_max_wall_seconds(
        &mut self,
        brief_id: &BriefId,
    ) -> Result<Option<u64>, EventSourceError> {
        Ok(self.budgets.get(&brief_id.0).copied())
    }

    async fn last_trace_event_age(
        &mut self,
        brief_id: &BriefId,
        _now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        Ok(self.trace_ages.get(&brief_id.0).copied())
    }

    async fn body_age_seconds(
        &mut self,
        brief_id: &BriefId,
        _now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        Ok(self.body_ages.get(&brief_id.0).copied())
    }

    async fn list_no_state_orphan_ids(&mut self) -> Result<Vec<BriefId>, EventSourceError> {
        Ok(self
            .no_state_orphan_ids
            .iter()
            .map(|id| BriefId(id.clone()))
            .collect())
    }

    async fn throttled_seconds(
        &mut self,
        brief_id: &BriefId,
        since: Ts,
        _now: Ts,
    ) -> Result<u64, EventSourceError> {
        self.throttle_calls
            .lock()
            .await
            .push((brief_id.clone(), since));
        match self.throttle_discounts.get(&brief_id.0) {
            Some(Some(n)) => Ok(*n),
            Some(None) => Err(EventSourceError::Backend {
                detail: "simulated throttle-read error".into(),
            }),
            None => Ok(0),
        }
    }

    async fn container_liveness(
        &mut self,
        agent_id: &str,
    ) -> Result<ContainerLiveness, EventSourceError> {
        Ok(
            if self.containers_alive.get(agent_id).copied().unwrap_or(true) {
                ContainerLiveness::Alive
            } else {
                ContainerLiveness::Gone
            },
        )
    }
}

#[derive(Clone, Default)]
struct MockSink {
    pushed: Arc<Mutex<Vec<(BriefId, BriefEvent)>>>,
    killed: Arc<Mutex<Vec<BriefId>>>,
    deleted: Arc<Mutex<Vec<BriefId>>>,
    terminated: Arc<Mutex<Vec<(BriefId, Reason)>>>,
}

#[async_trait]
impl ReaperSink for MockSink {
    async fn push_event(
        &mut self,
        brief_id: &BriefId,
        event: &BriefEvent,
    ) -> Result<(), EventSourceError> {
        self.pushed
            .lock()
            .await
            .push((brief_id.clone(), event.clone()));
        Ok(())
    }
    async fn kill_containers(&mut self, brief_id: &BriefId) {
        self.killed.lock().await.push(brief_id.clone());
    }
    async fn delete_orphan_keys(&mut self, brief_id: &BriefId) {
        self.deleted.lock().await.push(brief_id.clone());
    }
    async fn terminate_orphan(&mut self, brief_id: &BriefId, reason: Reason) {
        self.terminated
            .lock()
            .await
            .push((brief_id.clone(), reason));
    }
}

// ---------------------------------------------------------------------------
// 1. Discount prevents reap when effective elapsed is under budget
// ---------------------------------------------------------------------------

#[tokio::test]
async fn throttle_discount_prevents_reap_when_effective_elapsed_under_budget(
) -> Result<(), Box<dyn std::error::Error>> {
    // Brief elapsed: 2500s. Budget: 2400s. Discount: 200s.
    // Effective budget: 2400 + 200 = 2600. 2500 > 2600? No → not reaped.
    let at_secs: i64 = 0;
    let now_secs: i64 = 2500;
    let mut inv = ThrottleMockInventory {
        records: vec![record("brf_throttled", walking_coder("c"), at_secs)],
        budgets: HashMap::from([("brf_throttled".into(), 2400u64)]),
        throttle_discounts: HashMap::from([("brf_throttled".into(), Some(200u64))]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;
    assert_eq!(
        reaped, 0,
        "throttle discount must prevent a reap when effective elapsed < budget"
    );
    assert!(sink.pushed.lock().await.is_empty());
    Ok(())
}

// ---------------------------------------------------------------------------
// 2. Brief reaped when elapsed exceeds budget + discount
// ---------------------------------------------------------------------------

#[tokio::test]
async fn throttle_discount_still_reaps_when_elapsed_exceeds_budget_plus_discount(
) -> Result<(), Box<dyn std::error::Error>> {
    // Brief elapsed: 3000s. Budget: 2400s. Discount: 200s.
    // Effective budget: 2600. 3000 > 2600? Yes → reaped.
    let at_secs: i64 = 0;
    let now_secs: i64 = 3000;
    let mut inv = ThrottleMockInventory {
        records: vec![record("brf_over", walking_coder("c"), at_secs)],
        budgets: HashMap::from([("brf_over".into(), 2400u64)]),
        throttle_discounts: HashMap::from([("brf_over".into(), Some(200u64))]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;
    assert_eq!(reaped, 1, "must reap when elapsed > budget + discount");
    let pushed = sink.pushed.lock().await.clone();
    assert_eq!(pushed.len(), 1);
    assert!(matches!(pushed[0].1, BriefEvent::BudgetExhausted));
    Ok(())
}

// ---------------------------------------------------------------------------
// 3. Boundary: elapsed == budget + discount is NOT orphan (strict >)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn throttle_discount_boundary_exactly_at_effective_budget_is_not_orphan(
) -> Result<(), Box<dyn std::error::Error>> {
    // Brief elapsed: 2600s. Budget: 2400s. Discount: 200s.
    // Effective budget: 2600. 2600 > 2600? No (strict >) → not reaped.
    let at_secs: i64 = 0;
    let now_secs: i64 = 2600;
    let mut inv = ThrottleMockInventory {
        records: vec![record("brf_boundary", walking_coder("c"), at_secs)],
        budgets: HashMap::from([("brf_boundary".into(), 2400u64)]),
        throttle_discounts: HashMap::from([("brf_boundary".into(), Some(200u64))]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;
    assert_eq!(
        reaped, 0,
        "elapsed == budget + discount must be exactly at boundary (not orphan per strict >)"
    );
    Ok(())
}

#[tokio::test]
async fn throttle_discount_one_second_past_effective_budget_is_orphan(
) -> Result<(), Box<dyn std::error::Error>> {
    // Brief elapsed: 2601s. Budget: 2400s. Discount: 200s.
    // Effective budget: 2600. 2601 > 2600? Yes → reaped.
    let at_secs: i64 = 0;
    let now_secs: i64 = 2601;
    let mut inv = ThrottleMockInventory {
        records: vec![record("brf_one_over", walking_coder("c"), at_secs)],
        budgets: HashMap::from([("brf_one_over".into(), 2400u64)]),
        throttle_discounts: HashMap::from([("brf_one_over".into(), Some(200u64))]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;
    assert_eq!(reaped, 1, "one second past effective budget must be reaped");
    Ok(())
}

// ---------------------------------------------------------------------------
// 4. Reader error → zero discount → brief reaped at raw budget
// ---------------------------------------------------------------------------

#[tokio::test]
async fn throttle_reader_error_falls_back_to_zero_discount(
) -> Result<(), Box<dyn std::error::Error>> {
    // throttled_seconds returns Err; discount falls back to 0; brief is past
    // raw budget → reaped (no immortal brief on a failing read).
    let at_secs: i64 = 0;
    let now_secs: i64 = 2500;
    let mut inv = ThrottleMockInventory {
        records: vec![record("brf_err", walking_coder("c"), at_secs)],
        budgets: HashMap::from([("brf_err".into(), 2400u64)]),
        // None → simulates Err
        throttle_discounts: HashMap::from([("brf_err".into(), None)]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;
    assert_eq!(
        reaped, 1,
        "reader error must fall back to zero discount: brief past raw budget is reaped"
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// 5. Stale-trace probe unaffected by throttle discount
// ---------------------------------------------------------------------------

#[tokio::test]
async fn stale_trace_probe_fires_regardless_of_throttle_discount(
) -> Result<(), Box<dyn std::error::Error>> {
    // Brief is 60s old (well within the 2400s budget, even without discount).
    // Its trace has been silent 700s (past STALE_TRACE_THRESHOLD_SECONDS=600).
    // A large throttle discount is present but the stale-trace path does NOT
    // consult it — the brief should still be reaped via the stale-trace sweep.
    let now_secs: i64 = 10_000;
    let mut inv = ThrottleMockInventory {
        records: vec![record("brf_quiet", walking_coder("c"), now_secs - 60)],
        budgets: HashMap::from([("brf_quiet".into(), 2400u64)]),
        trace_ages: HashMap::from([("brf_quiet".into(), 700u64)]),
        // Large discount that would fully cover the 60s of wall-clock elapsed —
        // the stale-trace path must still fire.
        throttle_discounts: HashMap::from([("brf_quiet".into(), Some(2400u64))]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;
    assert_eq!(
        reaped, 1,
        "stale-trace probe must fire even when a large throttle discount is present"
    );
    let pushed = sink.pushed.lock().await.clone();
    assert_eq!(pushed.len(), 1);
    assert!(matches!(pushed[0].1, BriefEvent::BudgetExhausted));
    Ok(())
}

#[tokio::test]
async fn stale_trace_alive_brief_with_discount_is_not_reaped(
) -> Result<(), Box<dyn std::error::Error>> {
    // Brief is trace-active (age 10s < 600s threshold) and has elapsed only
    // 60s. With or without discount, it is healthy. Sanity check.
    let now_secs: i64 = 10_000;
    let mut inv = ThrottleMockInventory {
        records: vec![record("brf_alive", walking_coder("c"), now_secs - 60)],
        budgets: HashMap::from([("brf_alive".into(), 2400u64)]),
        trace_ages: HashMap::from([("brf_alive".into(), 10u64)]),
        throttle_discounts: HashMap::from([("brf_alive".into(), Some(500u64))]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;
    assert_eq!(reaped, 0, "healthy trace-active brief must not be reaped");
    assert!(sink.pushed.lock().await.is_empty());
    Ok(())
}

// ---------------------------------------------------------------------------
// 6. Container-orphan probe unaffected by throttle discount
// ---------------------------------------------------------------------------

#[tokio::test]
async fn container_orphan_fires_regardless_of_throttle_discount(
) -> Result<(), Box<dyn std::error::Error>> {
    // Container gone, trace quiet 120s (past CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS=60),
    // well within the 2400s wall-clock budget (brief is only 120s old).
    // A very large throttle discount is present. The container-orphan probe
    // fires on direct evidence (dead container + quiet trace) and must not be
    // suppressed by any discount value.
    let now_secs: i64 = 10_000;
    let mut inv = ThrottleMockInventory {
        records: vec![record(
            "brf_dead_c",
            walking_coder("agent_gone"),
            now_secs - 120,
        )],
        budgets: HashMap::from([("brf_dead_c".into(), 2400u64)]),
        trace_ages: HashMap::from([("brf_dead_c".into(), 120u64)]),
        containers_alive: HashMap::from([("agent_gone".into(), false)]),
        // Discount large enough to cover the 120s elapsed — must not matter
        throttle_discounts: HashMap::from([("brf_dead_c".into(), Some(2400u64))]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;
    assert_eq!(
        reaped, 1,
        "container-orphan probe must fire even with a large throttle discount"
    );
    let terminated = sink.terminated.lock().await.clone();
    assert_eq!(
        terminated.len(),
        1,
        "terminal :state must be written directly"
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// 7. Attempt scoping: throttled_seconds is called with since = record.at
// ---------------------------------------------------------------------------

#[tokio::test]
async fn throttle_discount_attempt_scoping_passes_record_at_as_since(
) -> Result<(), Box<dyn std::error::Error>> {
    // Verifies that process_record passes record.at as the `since` parameter
    // to throttled_seconds. Each Walking re-stamp resets record.at (new
    // attempt), which naturally resets the window — the correct `since` value
    // is the single mechanism that enforces attempt scoping.
    let at_secs: i64 = 5_000;
    let now_secs: i64 = 5_000 + 2500; // 2500s elapsed, 200s discount → not reaped
    let throttle_calls = Arc::new(Mutex::new(Vec::<(BriefId, Ts)>::new()));
    let mut inv = ThrottleMockInventory {
        records: vec![record("brf_scope", walking_coder("c"), at_secs)],
        budgets: HashMap::from([("brf_scope".into(), 2400u64)]),
        throttle_discounts: HashMap::from([("brf_scope".into(), Some(200u64))]),
        throttle_calls: Arc::clone(&throttle_calls),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await?;

    let calls = throttle_calls.lock().await.clone();
    assert!(
        !calls.is_empty(),
        "throttled_seconds must be called for a non-terminal brief"
    );
    let (ref called_brief, ref called_since) = calls[0];
    assert_eq!(called_brief.0, "brf_scope", "called for the correct brief");
    assert_eq!(
        *called_since,
        ts(at_secs),
        "since must equal record.at so only events in the current attempt are counted"
    );
    Ok(())
}
