//! Regression pins for INV-brief_lifecycle-terminal-reaps-agents.
//!
//! When `projector_task` observes a terminal FSM transition (Shipped or
//! Failed) it MUST invoke the reaper sink's `kill_containers` exactly once,
//! after the terminal state record is durably written. A kill that fails
//! (returns `()` internally) must not alter the written terminal state.
//!
//! All assertions are event-driven: the task is awaited directly — no
//! sleeps, no poll loops.

use async_trait::async_trait;
use orchestrator_runtime::lifecycle_driver::projector_task;
use orchestrator_runtime::lifecycle_ports::{
    EventSource, EventSourceError, StateProjector, StateProjectorError,
};
use orchestrator_runtime::reaper_ports::ReaperSink;
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, BriefStateRecord, GatePolicy, NodeConfig, Reason, WalkConfig,
    DEFAULT_ATTEMPT_CAP,
};
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::{now, BriefId};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// Helpers shared across tests
// ---------------------------------------------------------------------------

/// Single-node topology with no adjacency: entry node is the canonical coder
/// role, no downstream gates. `CoderDoneNoOp` ships immediately;
/// `BudgetExhausted` fails immediately from any non-terminal state.
fn no_gates() -> (Arc<orchestrator_types::lifecycle::WalkConfig>, Arc<NodeId>) {
    let entry = NodeId("coder-claude-agentry".into());
    let mut node_configs = HashMap::new();
    node_configs.insert(
        entry.clone(),
        NodeConfig {
            class: NodeClass("container_bound".into()),
            expected_inbound: vec![],
            policy: GatePolicy::AllMustPass,
        },
    );
    let cfg = WalkConfig {
        adjacency: HashMap::new(),
        node_configs,
        max_attempts: DEFAULT_ATTEMPT_CAP,
    };
    (Arc::new(cfg), Arc::new(entry))
}

struct MemEventSource {
    events: VecDeque<BriefEvent>,
}

#[async_trait]
impl EventSource for MemEventSource {
    async fn next(&mut self) -> Result<Option<BriefEvent>, EventSourceError> {
        Ok(self.events.pop_front())
    }
}

struct MemStateProjector {
    written: Arc<Mutex<Vec<(BriefStateRecord, String)>>>,
}

#[async_trait]
impl StateProjector for MemStateProjector {
    async fn write(
        &mut self,
        record: &BriefStateRecord,
        cursor: &str,
    ) -> Result<(), StateProjectorError> {
        self.written
            .lock()
            .expect("MemStateProjector mutex")
            .push((record.clone(), cursor.to_string()));
        Ok(())
    }
}

/// Records every `kill_containers` invocation. The `kill_fails` flag
/// simulates a kill that returns `()` without acting (the production
/// implementation logs WARN and returns on podman errors).
struct KillCountSink {
    kills: Arc<Mutex<Vec<BriefId>>>,
    kill_fails: bool,
}

impl KillCountSink {
    fn counting() -> Self {
        Self {
            kills: Arc::new(Mutex::new(Vec::new())),
            kill_fails: false,
        }
    }

    fn failing() -> Self {
        Self {
            kills: Arc::new(Mutex::new(Vec::new())),
            kill_fails: true,
        }
    }

    fn kill_count(&self) -> usize {
        self.kills.lock().expect("kills mutex").len()
    }
}

#[async_trait]
impl ReaperSink for KillCountSink {
    async fn push_event(
        &mut self,
        _brief_id: &BriefId,
        _event: &BriefEvent,
    ) -> Result<(), EventSourceError> {
        Ok(())
    }

    async fn kill_containers(&mut self, brief_id: &BriefId) {
        self.kills
            .lock()
            .expect("kills mutex")
            .push(brief_id.clone());
        // When kill_fails is true, simulate an internal failure that still
        // returns () — same as the production RedisReaperSink when podman
        // exits non-zero. The kill is recorded for assertion purposes.
        if self.kill_fails {
            // No further action: simulate podman kill returning an error
            // that is logged (WARN) and swallowed.
        }
    }

    async fn delete_orphan_keys(&mut self, _brief_id: &BriefId) {}
}

// ---------------------------------------------------------------------------
// Test 1: terminal Shipped → kill_containers fires exactly once
// ---------------------------------------------------------------------------

/// Drive `projector_task` to terminal `Shipped` via `CoderDoneNoOp` and
/// assert that `kill_containers` fires exactly once after the terminal
/// state record is written.
#[tokio::test]
async fn terminal_shipped_reaps_containers_exactly_once() {
    let brief_id = BriefId("brf_term_reap_shipped".into());

    let events = VecDeque::from(vec![
        BriefEvent::CoderStarted {
            agent_id: "agent-shipped".into(),
            role_name: "coder-claude-agentry".into(),
            started_at: now(),
        },
        BriefEvent::CoderDoneNoOp {
            reason: "no diff against base".into(),
        },
    ]);

    let written: Arc<Mutex<Vec<(BriefStateRecord, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let source: Box<dyn EventSource + Send> = Box::new(MemEventSource { events });
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector {
        written: Arc::clone(&written),
    });
    let sink = KillCountSink::counting();
    let kills = Arc::clone(&sink.kills);

    let (walk_config, entry_node) = no_gates();
    projector_task(
        brief_id.clone(),
        source,
        projector,
        None,
        walk_config,
        entry_node,
        None,
        Some(Box::new(sink)),
    )
    .await
    .expect("projector_task: Shipped path");

    // Terminal state was written.
    let log = written.lock().expect("mutex").clone();
    assert!(
        log.iter()
            .any(|(r, _)| matches!(r.state, BriefState::Shipped)),
        "projector must write terminal Shipped record; got {log:?}"
    );

    // kill_containers fired exactly once for this brief.
    let killed = kills.lock().expect("kills mutex").clone();
    assert_eq!(
        killed.len(),
        1,
        "kill_containers must fire exactly once on terminal Shipped; got {killed:?}"
    );
    assert_eq!(
        killed[0], brief_id,
        "kill_containers must target the brief's own id"
    );
}

// ---------------------------------------------------------------------------
// Test 2: terminal Failed → kill_containers fires exactly once
// ---------------------------------------------------------------------------

/// Drive `projector_task` to terminal `Failed{BudgetExhausted}` and assert
/// that `kill_containers` fires exactly once after the terminal state record
/// is written.
#[tokio::test]
async fn terminal_failed_reaps_containers_exactly_once() {
    let brief_id = BriefId("brf_term_reap_failed".into());

    let events = VecDeque::from(vec![BriefEvent::BudgetExhausted]);

    let written: Arc<Mutex<Vec<(BriefStateRecord, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let source: Box<dyn EventSource + Send> = Box::new(MemEventSource { events });
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector {
        written: Arc::clone(&written),
    });
    let sink = KillCountSink::counting();
    let kills = Arc::clone(&sink.kills);

    let (walk_config, entry_node) = no_gates();
    projector_task(
        brief_id.clone(),
        source,
        projector,
        None,
        walk_config,
        entry_node,
        None,
        Some(Box::new(sink)),
    )
    .await
    .expect("projector_task: Failed path");

    // Terminal state was written.
    let log = written.lock().expect("mutex").clone();
    assert!(
        log.iter().any(|(r, _)| matches!(
            r.state,
            BriefState::Failed {
                reason: Reason::BudgetExhausted
            }
        )),
        "projector must write terminal Failed{{BudgetExhausted}}; got {log:?}"
    );

    // kill_containers fired exactly once for this brief.
    let killed = kills.lock().expect("kills mutex").clone();
    assert_eq!(
        killed.len(),
        1,
        "kill_containers must fire exactly once on terminal Failed; got {killed:?}"
    );
    assert_eq!(
        killed[0], brief_id,
        "kill_containers must target the brief's own id"
    );
}

// ---------------------------------------------------------------------------
// Test 3: kill failure → terminal record unchanged
// ---------------------------------------------------------------------------

/// When `kill_containers` fails internally (returns `()` without acting —
/// same as the production path when podman exits non-zero), the terminal
/// state record written before the kill must remain the terminal state.
/// A kill failure must never alter the verdict.
#[tokio::test]
async fn kill_failure_leaves_terminal_record_unchanged() {
    let brief_id = BriefId("brf_term_reap_kill_fail".into());

    let events = VecDeque::from(vec![BriefEvent::BudgetExhausted]);

    let written: Arc<Mutex<Vec<(BriefStateRecord, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let source: Box<dyn EventSource + Send> = Box::new(MemEventSource { events });
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector {
        written: Arc::clone(&written),
    });
    // Sink that simulates a failed kill (records the call but does nothing).
    let sink = KillCountSink::failing();

    let (walk_config, entry_node) = no_gates();
    projector_task(
        brief_id.clone(),
        source,
        projector,
        None,
        walk_config,
        entry_node,
        None,
        Some(Box::new(sink)),
    )
    .await
    .expect("projector_task: kill-failure path must still return Ok");

    // The terminal record must be the terminal state regardless of kill outcome.
    let log = written.lock().expect("mutex").clone();
    let last = log
        .last()
        .expect("at least one state record must be written");
    assert!(
        matches!(
            last.0.state,
            BriefState::Failed {
                reason: Reason::BudgetExhausted
            }
        ),
        "kill failure must leave terminal record as Failed{{BudgetExhausted}}; got {:?}",
        last.0.state
    );
}
