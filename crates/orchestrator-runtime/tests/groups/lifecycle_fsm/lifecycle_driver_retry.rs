//! Bounded transient-error retry in `projector_task`'s `source.next()` call.
//!
//! Issue #594: a single redis backend timeout used to kill the projector
//! task and silently orphan the brief. The fix wraps `source.next()` in
//! a bounded retry loop that only re-tries on transient errors (Display
//! text contains `timed out` or `connection reset`); other Err variants
//! still propagate as before. These tests pin the contract by driving
//! `projector_task` with fake `EventSource` impls that return Err on the
//! first N calls.

use async_trait::async_trait;
use orchestrator_runtime::lifecycle_driver::projector_task;
use orchestrator_runtime::lifecycle_ports::{
    EventSource, EventSourceError, StateProjector, StateProjectorError,
};
use orchestrator_types::lifecycle::{BriefEvent, BriefState, BriefStateRecord, Reason};
use orchestrator_types::{now, BriefId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Single-node `WalkConfig` with `coder-claude-agentry` as the entry
/// node — the same pattern used in `lifecycle_failed_cleanup`. Enough
/// surface to drive `projector_task` through one legal transition
/// (`Submitted → Walking{coder}`) when a `CoderStarted` event arrives.
fn no_gates() -> (
    std::sync::Arc<orchestrator_types::lifecycle::WalkConfig>,
    std::sync::Arc<orchestrator_types::team::NodeId>,
) {
    use orchestrator_types::lifecycle::{GatePolicy, NodeConfig, WalkConfig};
    use orchestrator_types::team::{NodeClass, NodeId};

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
        max_attempts: orchestrator_types::lifecycle::DEFAULT_ATTEMPT_CAP,
    };
    (std::sync::Arc::new(cfg), std::sync::Arc::new(entry))
}

/// Programmable `EventSource` used by the retry tests. Each call to
/// `next()` consumes one entry from `script`; the call count is exposed
/// through a shared `Arc<Mutex<u32>>` so tests can pin the exact number
/// of attempts made.
struct ScriptedEventSource {
    /// Front-popped on each `next()` call. The unit-test driver stops
    /// once the script is exhausted.
    script: std::collections::VecDeque<Result<Option<BriefEvent>, EventSourceError>>,
    calls: Arc<Mutex<u32>>,
}

#[async_trait]
impl EventSource for ScriptedEventSource {
    async fn next(&mut self) -> Result<Option<BriefEvent>, EventSourceError> {
        *self.calls.lock().expect("calls mutex poisoned") += 1;
        self.script
            .pop_front()
            .expect("ScriptedEventSource script exhausted — test bug")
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
        last_trace_id: &str,
    ) -> Result<(), StateProjectorError> {
        self.written
            .lock()
            .expect("written mutex poisoned")
            .push((record.clone(), last_trace_id.to_string()));
        Ok(())
    }
}

fn transient_timed_out() -> EventSourceError {
    EventSourceError::Backend {
        detail: "timed out".to_string(),
    }
}

fn transient_connection_reset() -> EventSourceError {
    EventSourceError::Backend {
        detail: "connection reset by peer".to_string(),
    }
}

fn non_transient() -> EventSourceError {
    EventSourceError::Parse {
        detail: "decode error: bad payload".to_string(),
    }
}

/// Two transient `timed out` errors must not exit the projector task;
/// the third successful `next()` returns `CoderStarted` and one state
/// is projected.
#[tokio::test]
async fn projector_task_retries_transient_then_succeeds() {
    let bid = BriefId("brf_proj_retry_then_ok".into());
    let calls = Arc::new(Mutex::new(0u32));

    let mut script: std::collections::VecDeque<Result<Option<BriefEvent>, EventSourceError>> =
        std::collections::VecDeque::new();
    script.push_back(Err(transient_timed_out()));
    script.push_back(Err(transient_connection_reset()));
    script.push_back(Ok(Some(BriefEvent::CoderStarted {
        agent_id: "agent-1".into(),
        role_name: "coder-claude-agentry".into(),
        started_at: now(),
    })));
    script.push_back(Ok(None));

    let source: Box<dyn EventSource + Send> = Box::new(ScriptedEventSource {
        script,
        calls: Arc::clone(&calls),
    });

    let written: Arc<Mutex<Vec<(BriefStateRecord, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector {
        written: Arc::clone(&written),
    });

    let (walk_config, entry_node) = no_gates();
    projector_task(
        bid,
        source,
        projector,
        None,
        walk_config,
        entry_node,
        None,
        None,
        None,
    )
    .await
    .expect("projector_task should succeed when transient retries recover");

    let total_calls = *calls.lock().expect("calls mutex");
    assert_eq!(
        total_calls, 4,
        "exactly 4 source.next() calls: 2 transient errors + 1 success + 1 None"
    );
    let log = written.lock().expect("written mutex").clone();
    // #1298 — the trailing Ok(None) from the test source triggers the
    // orphan-guard terminal write, so the log carries TWO records:
    // (1) the Walking{coder} write from the successful CoderStarted, and
    // (2) the Failed{DaemonError} orphan-guard write triggered by Ok(None).
    assert_eq!(
        log.len(),
        2,
        "two writes: Walking{{coder}} from CoderStarted + orphan-guard Failed from Ok(None)"
    );
    assert!(
        matches!(log[0].0.state, BriefState::Walking { .. }),
        "first write should be Walking{{coder}}; got {:?}",
        log[0].0.state
    );
    assert!(
        matches!(
            log[1].0.state,
            BriefState::Failed {
                reason: Reason::DaemonError { .. }
            }
        ),
        "second write should be orphan-guard Failed{{DaemonError}}; got {:?}",
        log[1].0.state
    );
}

/// A source that ALWAYS returns the transient error must exit after
/// exactly `PROJECTOR_NEXT_MAX_ATTEMPTS` attempts. The constant's value
/// (5) is pinned by observation here rather than by importing the
/// constant — the brief deliberately keeps it private.
#[tokio::test]
async fn projector_task_exhausts_transient_retries_and_exits() {
    let bid = BriefId("brf_proj_retry_exhaust".into());
    let calls = Arc::new(Mutex::new(0u32));

    let mut script: std::collections::VecDeque<Result<Option<BriefEvent>, EventSourceError>> =
        std::collections::VecDeque::new();
    for _ in 0..16 {
        script.push_back(Err(transient_timed_out()));
    }

    let source: Box<dyn EventSource + Send> = Box::new(ScriptedEventSource {
        script,
        calls: Arc::clone(&calls),
    });

    let written: Arc<Mutex<Vec<(BriefStateRecord, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector {
        written: Arc::clone(&written),
    });

    let (walk_config, entry_node) = no_gates();
    let result = projector_task(
        bid,
        source,
        projector,
        None,
        walk_config,
        entry_node,
        None,
        None,
        None,
    )
    .await;

    // #1298 — projector_task now returns Ok after writing the orphan-guard
    // terminal Failed{DaemonError}; the caller has detached, so propagating
    // Err loses the signal and re-orphans the brief.
    assert!(
        result.is_ok(),
        "projector_task must return Ok after orphan-guard writes terminal Failed; got {result:?}"
    );
    let total_calls = *calls.lock().expect("calls mutex");
    assert_eq!(
        total_calls, 5,
        "PROJECTOR_NEXT_MAX_ATTEMPTS pin: initial attempt + 4 retries = 5 calls"
    );
    let log = written.lock().expect("written mutex").clone();
    assert_eq!(
        log.len(),
        1,
        "exactly one state written: the orphan-guard Failed{{DaemonError}} terminal record"
    );
    assert!(
        matches!(
            log[0].0.state,
            BriefState::Failed {
                reason: Reason::DaemonError { .. }
            }
        ),
        "orphan-guard record must be Failed{{DaemonError}}; got {:?}",
        log[0].0.state
    );
}

/// A non-transient Err (`Parse` / `decode error: bad payload`) must
/// exit immediately on the first call — no retries, no backoff sleeps.
#[tokio::test]
async fn projector_task_exits_immediately_on_non_transient_error() {
    let bid = BriefId("brf_proj_nontransient".into());
    let calls = Arc::new(Mutex::new(0u32));

    let mut script: std::collections::VecDeque<Result<Option<BriefEvent>, EventSourceError>> =
        std::collections::VecDeque::new();
    script.push_back(Err(non_transient()));

    let source: Box<dyn EventSource + Send> = Box::new(ScriptedEventSource {
        script,
        calls: Arc::clone(&calls),
    });

    let written: Arc<Mutex<Vec<(BriefStateRecord, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector {
        written: Arc::clone(&written),
    });

    let start = tokio::time::Instant::now();
    let (walk_config, entry_node) = no_gates();
    let result = projector_task(
        bid,
        source,
        projector,
        None,
        walk_config,
        entry_node,
        None,
        None,
        None,
    )
    .await;
    let elapsed = start.elapsed();

    // #1298 — projector_task now returns Ok after writing the orphan-guard
    // terminal Failed{DaemonError}; the original error text is carried in
    // the Reason::DaemonError detail.
    assert!(
        result.is_ok(),
        "projector_task must return Ok after orphan-guard writes terminal Failed; got {result:?}"
    );
    let total_calls = *calls.lock().expect("calls mutex");
    assert_eq!(
        total_calls, 1,
        "non-transient errors must NOT trigger any retry — exactly one source.next() call"
    );
    assert!(
        elapsed < std::time::Duration::from_millis(200),
        "non-transient exit must not sleep on the retry backoff schedule; elapsed: {elapsed:?}"
    );
    let log = written.lock().expect("written mutex").clone();
    assert_eq!(
        log.len(),
        1,
        "exactly one state written: the orphan-guard Failed{{DaemonError}} terminal record"
    );
    assert!(
        matches!(
            log[0].0.state,
            BriefState::Failed {
                reason: Reason::DaemonError { .. }
            }
        ),
        "orphan-guard record must be Failed{{DaemonError}}; got {:?}",
        log[0].0.state
    );
}

#[tokio::test]
async fn projector_task_writes_orphan_guard_terminal_on_non_transient_error() {
    // #1298: a non-transient error mid-FSM, with the in-memory state still
    // non-terminal, must NOT leave the brief frozen Walking. The caller
    // detaches after 60s, so propagating Err loses the signal and orphans
    // the brief. projector_task instead writes a terminal Failed{DaemonError}
    // (orphan-guard) and returns Ok.
    let bid = BriefId("brf_orphan_guard".into());
    let calls = Arc::new(Mutex::new(0u32));

    let mut script: std::collections::VecDeque<Result<Option<BriefEvent>, EventSourceError>> =
        std::collections::VecDeque::new();
    script.push_back(Err(non_transient()));

    let source: Box<dyn EventSource + Send> = Box::new(ScriptedEventSource {
        script,
        calls: Arc::clone(&calls),
    });

    let written: Arc<Mutex<Vec<(BriefStateRecord, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector {
        written: Arc::clone(&written),
    });

    let (walk_config, entry_node) = no_gates();
    projector_task(
        bid,
        source,
        projector,
        None,
        walk_config,
        entry_node,
        None,
        None,
        None,
    )
    .await
    .expect("projector_task must return Ok after the orphan-guard terminal write (#1298)");

    let log = written.lock().expect("written mutex").clone();
    assert_eq!(
        log.len(),
        1,
        "orphan-guard writes exactly one terminal record on non-terminal error exit"
    );
    assert!(
        matches!(
            log[0].0.state,
            BriefState::Failed {
                reason: Reason::DaemonError { .. }
            }
        ),
        "orphan-guard terminal state must be Failed{{DaemonError}}, got {:?}",
        log[0].0.state
    );
}
