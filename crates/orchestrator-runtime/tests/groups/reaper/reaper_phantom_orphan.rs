//! Regression test for #969 Slice A: the reaper must short-circuit on
//! `verdict_emitted` before applying wall-clock or stale-trace checks.
//!
//! Exercises `reaper_ports::tick` directly against a hand-rolled
//! BriefInventory + ReaperSink pair. The inventory yields a single
//! Walking record whose age exceeds the budget (so `is_orphan` would
//! normally fire), but whose `verdict_emitted` method returns `Ok(true)`.
//! The test asserts the reaper skips the brief entirely: `reaped == 0`
//! and the sink sees zero `push_event` calls.

use std::sync::Arc;

use crate::probe_executor::ProbeExecutor;
use async_trait::async_trait;
use chrono::TimeZone;
use orchestrator_runtime::lifecycle_ports::EventSourceError;
use orchestrator_runtime::reaper_ports::{self as reaper, BriefInventory, ReaperSink};
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, BriefStateRecord, RetryBudget, DEFAULT_ATTEMPT_CAP,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{BriefId, Ts};
use tokio::sync::Mutex;

fn ts(secs: i64) -> Ts {
    chrono::Utc.timestamp_opt(secs, 0).single().expect("ts")
}

fn fresh_retry() -> RetryBudget {
    RetryBudget {
        attempt: 1,
        max: DEFAULT_ATTEMPT_CAP,
    }
}

/// Inventory that returns exactly one Walking record with a
/// budget-exceeding age AND overrides `verdict_emitted` to return true.
struct TestInventory {
    record: BriefStateRecord,
    budget: u64,
}

#[async_trait]
impl BriefInventory for TestInventory {
    async fn list_state_records(&mut self) -> Result<Vec<BriefStateRecord>, EventSourceError> {
        Ok(vec![self.record.clone()])
    }

    async fn read_max_wall_seconds(
        &mut self,
        _brief_id: &BriefId,
    ) -> Result<Option<u64>, EventSourceError> {
        Ok(Some(self.budget))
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
        _brief_id: &BriefId,
        _now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        Ok(None)
    }

    async fn list_no_state_orphan_ids(&mut self) -> Result<Vec<BriefId>, EventSourceError> {
        Ok(vec![])
    }

    async fn verdict_emitted(&mut self, _brief_id: &BriefId) -> Result<bool, EventSourceError> {
        Ok(true)
    }
}

/// Sink that records every push_event call so the test can assert zero calls.
#[derive(Clone, Default)]
struct TestSink {
    pushed: Arc<Mutex<Vec<(BriefId, BriefEvent)>>>,
}

#[async_trait]
impl ReaperSink for TestSink {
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

    async fn kill_containers(&mut self, _brief_id: &BriefId) {}

    async fn delete_orphan_keys(&mut self, _brief_id: &BriefId) {}
}

// ---------------------------------------------------------------------------
// Regression: verdict_emitted short-circuit suppresses reaping
// ---------------------------------------------------------------------------

#[tokio::test]
async fn tick_skips_brief_with_verdict_emitted_flag() {
    // The brief is Walking at t=0; now is t=10_000s with a 1800s budget —
    // is_orphan would return true. However, verdict_emitted returns true,
    // so the reaper must short-circuit before any orphan check and emit
    // zero events.
    let budget: u64 = 1800;
    let record = BriefStateRecord {
        brief_id: BriefId("brf_phantom".into()),
        state: BriefState::Walking {
            node_id: NodeId("coder-claude-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::Coder {
                agent_id: "c".into(),
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        parent_brief_id: None,
        composition_role: None,
        at: ts(0),
    };

    let mut inv = TestInventory { record, budget };
    let mut sink = TestSink::default();

    let now = ts(10_000);
    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        &ProbeExecutor::all_alive(),
        budget,
        now,
    )
    .await
    .expect("tick");

    assert_eq!(
        reaped, 0,
        "verdict_emitted brief must not be counted as reaped"
    );
    assert!(
        sink.pushed.lock().await.is_empty(),
        "verdict_emitted brief must not trigger any push_event call"
    );
}
