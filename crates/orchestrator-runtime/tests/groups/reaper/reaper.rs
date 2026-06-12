//! Unit tests for the wall-clock reaper (L.5 of EPIC #246).
//!
//! Three slices:
//! 1. `is_orphan` boundary table — under / at / over budget, plus
//!    terminal-state immunity.
//! 2. End-to-end `reaper::tick` against mock inventory + sink fixtures.
//! 3. The FSM match arm: pushing the canonical budget-exhaustion event
//!    through `lifecycle::handle` lands a non-terminal brief in
//!    `Failed { reason: BudgetExhausted }`.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::TimeZone;
use orchestrator_fsm::handle;
use orchestrator_runtime::lifecycle_ports::EventSourceError;
use orchestrator_runtime::reaper_ports::{
    self as reaper, is_container_orphan, is_no_state_orphan, is_orphan, is_trace_orphan,
    BriefInventory, ContainerLiveness, ReaperSink, CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
    DEFAULT_WALL_CLOCK_SECONDS, NO_STATE_ORPHAN_THRESHOLD_SECONDS,
};
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, BriefStateRecord, GatePolicy, NodeConfig, Reason, RetryBudget,
    WalkConfig, DEFAULT_ATTEMPT_CAP,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::{BriefId, Ts};
use tokio::sync::Mutex;

/// Build the canonical (`WalkConfig`, entry-`NodeId`) pair used by every
/// reaper FSM test: a single-node topology rooted at the canonical coder
/// role. The reaper tests only push universal-arm events (BudgetExhausted)
/// — adjacency / per-node gate config never participates, so a one-node
/// graph is sufficient.
fn no_gates() -> (WalkConfig, NodeId) {
    let entry = NodeId("coder-claude-agentry".into());
    let mut node_configs = std::collections::HashMap::new();
    node_configs.insert(
        entry.clone(),
        NodeConfig {
            class: NodeClass("container_bound".into()),
            expected_inbound: vec![],
            policy: GatePolicy::AllMustPass,
        },
    );
    (
        WalkConfig {
            adjacency: std::collections::HashMap::new(),
            node_configs,
            max_attempts: orchestrator_types::lifecycle::DEFAULT_ATTEMPT_CAP,
        },
        entry,
    )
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

fn walking_stateless(node: &str) -> BriefState {
    BriefState::Walking {
        node_id: NodeId(node.into()),
        evidence: std::collections::BTreeMap::new(),
        run_data: RunData::None,
        retry: fresh_retry(),
        prior_round_findings: vec![],
        waived_findings: vec![],
    }
}

fn ts(secs: i64) -> Ts {
    chrono::Utc.timestamp_opt(secs, 0).single().expect("ts")
}

fn fresh_retry() -> RetryBudget {
    RetryBudget {
        attempt: 1,
        max: DEFAULT_ATTEMPT_CAP,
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
// is_orphan boundary table
// ---------------------------------------------------------------------------

#[test]
fn is_orphan_just_under_budget_is_false() {
    // 1799s elapsed against a 1800s budget — NOT orphan.
    let r = record("brf_under", walking_coder("c"), 1);
    assert!(!is_orphan(&r, ts(1800), 1800));
}

#[test]
fn is_orphan_exactly_at_budget_is_false() {
    // 1800s elapsed against a 1800s budget — boundary, NOT orphan.
    // Strict greater-than avoids double-fire on a freshly-stamped
    // record whose clock matches the budget exactly.
    let r = record(
        "brf_boundary",
        walking_stateless("ac-verifier-claude-agentry"),
        0,
    );
    assert!(!is_orphan(&r, ts(1800), 1800));
}

#[test]
fn is_orphan_one_second_over_budget_is_true() {
    let r = record("brf_over", walking_stateless("reviewer-claude-agentry"), 0);
    assert!(is_orphan(&r, ts(1801), 1800));
}

#[test]
fn is_orphan_terminal_shipped_is_false_regardless_of_elapsed() {
    let r = record("brf_shipped", BriefState::Shipped, 0);
    // a year past budget — still not orphan because it's terminal.
    assert!(!is_orphan(&r, ts(1800 + 365 * 86_400), 1800));
}

#[test]
fn is_orphan_terminal_failed_is_false_regardless_of_elapsed() {
    let r = record(
        "brf_failed",
        BriefState::Failed {
            reason: Reason::BudgetExhausted,
        },
        0,
    );
    assert!(!is_orphan(&r, ts(1_000_000), 1800));
}

#[test]
fn is_orphan_clock_skew_into_future_is_false() {
    // record.at > now (host clock skew). Defensive: don't reap.
    let r = record("brf_future", walking_coder("c"), 10_000);
    assert!(!is_orphan(&r, ts(0), 1800));
}

#[test]
fn is_orphan_skips_operator_decision() {
    // #1388: a brief parked at Walking{OperatorDecision} awaiting a captain
    // decision must NOT be wall-clock-reaped — it stays parked (and visible in
    // the dashboard) until the human/Commandant decides. The stale-trace sweep
    // already exempts it; the wall-clock budget must too, else a disagreement
    // that the operator hasn't decided yet is silently killed at budget.
    let r = record(
        "brf_parked",
        BriefState::Walking {
            node_id: NodeId("coder-claude-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::OperatorDecision {
                disagreements: vec![],
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        0,
    );
    // A year past budget — still not orphan because it awaits a decision.
    assert!(
        !is_orphan(&r, ts(1800 + 365 * 86_400), 1800),
        "Walking{{OperatorDecision}} must be exempt from the wall-clock reaper"
    );
}

#[test]
fn is_orphan_honors_two_boot_default_budget() {
    // slice 1504 (#1499): DEFAULT_WALL_CLOCK_SECONDS was raised from 1800 to
    // 2400 so a recon-phase two-pass brief (cheap recon boot + write boot) is
    // not reaped for the extra boot. Pin the boundary semantics: one second
    // under the default ceiling is NOT reaped; one second past IS.
    let r = record("brf_two_boot", walking_coder("c"), 0);
    assert!(
        !is_orphan(
            &r,
            ts(DEFAULT_WALL_CLOCK_SECONDS as i64 - 1),
            DEFAULT_WALL_CLOCK_SECONDS
        ),
        "one second under the two-boot default budget must NOT be reaped"
    );
    assert!(
        is_orphan(
            &r,
            ts(DEFAULT_WALL_CLOCK_SECONDS as i64 + 1),
            DEFAULT_WALL_CLOCK_SECONDS
        ),
        "one second past the two-boot default budget must be reaped"
    );
}

// ---------------------------------------------------------------------------
// Mocks for the tick-loop test
// ---------------------------------------------------------------------------

#[derive(Default)]
struct MockInventory {
    records: Vec<BriefStateRecord>,
    budgets: HashMap<String, u64>,
    trace_ages: HashMap<String, u64>,
    body_ages: HashMap<String, u64>,
    no_state_orphan_ids: Vec<String>,
    /// agent_id -> alive? Absent keys default to alive (`true`) so tests
    /// that do not model containers never trip the container-orphan path.
    containers_alive: HashMap<String, bool>,
}

#[async_trait]
impl BriefInventory for MockInventory {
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

    async fn container_liveness(
        &mut self,
        agent_id: &str,
    ) -> Result<ContainerLiveness, EventSourceError> {
        // Absent => alive, so every pre-#520 test (which sets no
        // containers_alive entries) keeps its old behaviour. The mock models
        // only the clean `Alive`/`Gone` corners; the `Uncertain` (flaky-probe)
        // path is covered by the pure `is_container_orphan` table above.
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
// reaper::tick — mixed input set
// ---------------------------------------------------------------------------

#[tokio::test]
async fn tick_emits_one_abort_for_one_expired_non_terminal_brief() {
    // Three records:
    //   - brf_fresh: non-terminal, well under budget — NOT reaped.
    //   - brf_expired: non-terminal, far past budget — REAPED.
    //   - brf_done: terminal Shipped, ancient — NOT reaped.
    let mut inv = MockInventory {
        records: vec![
            record("brf_fresh", walking_coder("c"), 9_900),
            record(
                "brf_expired",
                walking_stateless("ac-verifier-claude-agentry"),
                0,
            ),
            record("brf_done", BriefState::Shipped, 0),
        ],
        budgets: HashMap::from([
            ("brf_fresh".into(), 1800),
            ("brf_expired".into(), 1800),
            ("brf_done".into(), 1800),
        ]),
        trace_ages: HashMap::new(),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::new(),
    };
    let mut sink = MockSink::default();

    let now = ts(10_000);
    let reaped = reaper::tick(&mut inv, &mut sink, DEFAULT_WALL_CLOCK_SECONDS, now)
        .await
        .expect("tick");
    assert_eq!(reaped, 1, "exactly one brief reaped");

    let pushed = sink.pushed.lock().await.clone();
    assert_eq!(pushed.len(), 1, "exactly one event pushed");
    assert_eq!(
        pushed[0].0,
        BriefId("brf_expired".into()),
        "the expired brief was named in the push"
    );
    assert!(
        matches!(pushed[0].1, BriefEvent::BudgetExhausted),
        "canonical budget-exhaustion event"
    );

    let killed = sink.killed.lock().await.clone();
    assert_eq!(killed, vec![BriefId("brf_expired".into())]);
}

#[tokio::test]
async fn tick_uses_default_budget_when_brief_body_absent() {
    // Brief body missing from the inventory's budget map; reaper
    // falls back to the daemon-level default. Brief has been
    // Authoring for 2 hours — well past the 30 min default — so
    // it is reaped.
    let mut inv = MockInventory {
        records: vec![record("brf_no_body", walking_coder("c"), 0)],
        budgets: HashMap::new(),
        trace_ages: HashMap::new(),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::new(),
    };
    let mut sink = MockSink::default();

    let now = ts(2 * 3600);
    let reaped = reaper::tick(&mut inv, &mut sink, DEFAULT_WALL_CLOCK_SECONDS, now)
        .await
        .expect("tick");
    assert_eq!(reaped, 1);
}

#[tokio::test]
async fn tick_with_no_records_is_a_no_op() {
    let mut inv = MockInventory::default();
    let mut sink = MockSink::default();
    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(1_000_000),
    )
    .await
    .expect("tick");
    assert_eq!(reaped, 0);
    assert!(sink.pushed.lock().await.is_empty());
    assert!(sink.killed.lock().await.is_empty());
}

// ---------------------------------------------------------------------------
// FSM mapping — the canonical match arm the reaper relies on
// ---------------------------------------------------------------------------

#[test]
fn handle_maps_budget_exhausted_to_failed_with_budget_reason_from_every_non_terminal() {
    // The reaper pushes BriefEvent::BudgetExhausted; for the wall-clock
    // expiry path to land in terminal Failed{BudgetExhausted}, every
    // non-terminal state must accept the event and yield that exact
    // terminal. This pins the contract the reaper relies on.
    // Post-#495-beta-b: the only non-terminal states are `Submitted` and
    // `Walking { run_data: ... }`. The reaper's BudgetExhausted contract
    // must fire from each `RunData` variant a real brief can sit in
    // (Coder, PrTracking, OperatorDecision, Extension, None).
    let states = [
        BriefState::Submitted,
        BriefState::Walking {
            node_id: NodeId("coder-claude-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::Coder {
                agent_id: "c".into(),
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: NodeId("ac-verifier-claude-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::None,
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: NodeId("reviewer-claude-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::None,
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: NodeId("shipper-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::PrTracking {
                pr_number: 1,
                head_sha: "h".into(),
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: NodeId("ci-watcher-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::PrTracking {
                pr_number: 1,
                head_sha: "h".into(),
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: NodeId("coder-claude-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::OperatorDecision {
                disagreements: vec![],
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: NodeId("ext-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::Extension {
                data: serde_json::json!({}),
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
    ];
    let (walk_config, entry_node) = no_gates();
    for s in states {
        let next = handle(&s, &BriefEvent::BudgetExhausted, &walk_config, &entry_node)
            .unwrap_or_else(|_| panic!("BudgetExhausted denied from {s:?}"));
        assert_eq!(
            next,
            BriefState::Failed {
                reason: Reason::BudgetExhausted,
            },
            "from {s:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// is_trace_orphan — stale-trace probe boundary table
// ---------------------------------------------------------------------------

#[test]
fn is_trace_orphan_fires_when_above_threshold() {
    let r = record("brf_quiet", walking_coder("c"), 0);
    assert!(is_trace_orphan(&r, 700, 600));
}

#[test]
fn is_trace_orphan_skips_terminal() {
    let shipped = record("brf_shipped", BriefState::Shipped, 0);
    assert!(!is_trace_orphan(&shipped, 999, 600));

    let failed = record(
        "brf_failed",
        BriefState::Failed {
            reason: Reason::BudgetExhausted,
        },
        0,
    );
    assert!(!is_trace_orphan(&failed, 999, 600));
}

#[test]
fn is_trace_orphan_skips_awaiting_captain_decision() {
    let r = record(
        "brf_awaiting",
        BriefState::Walking {
            node_id: NodeId("coder-claude-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::OperatorDecision {
                disagreements: vec![],
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        0,
    );
    assert!(!is_trace_orphan(&r, 999, 600));
}

#[test]
fn is_trace_orphan_exempts_pr_tracking_ci_watch() {
    // #1386: a brief in Walking{PrTracking} is CI-watching — inherently
    // trace-quiet (the ci-watcher polls the forge, it emits no trace events).
    // It must NOT be swept as a trace-orphan even far past the threshold while
    // CI is still pending. The wall-clock `is_orphan` budget remains the
    // backstop against a CI that never terminates.
    let r = record(
        "brf_ci_watch",
        BriefState::Walking {
            node_id: NodeId("ci-watcher-agentry".into()),
            evidence: std::collections::BTreeMap::new(),
            run_data: RunData::PrTracking {
                pr_number: 42,
                head_sha: "deadbeef".into(),
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        0,
    );
    assert!(
        !is_trace_orphan(&r, 999, 600),
        "Walking{{PrTracking}} must be exempt from the trace-quiet sweep"
    );
}

// ---------------------------------------------------------------------------
// reaper::tick — stale-trace path distinct from wall-clock path
// ---------------------------------------------------------------------------

#[tokio::test]
async fn tick_reaps_stale_trace_orphan_distinctly_from_wall_clock() {
    // Brief is Authoring, only 60s old (well within the 1800s wall-clock
    // budget), but its trace stream has been silent 700s — past the
    // 600s STALE_TRACE_THRESHOLD_SECONDS. The stale-trace probe must
    // fire, push BudgetExhausted, and kill containers — same effects
    // as the wall-clock path.
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record("brf_quiet", walking_coder("c"), now_secs - 60)],
        budgets: HashMap::from([("brf_quiet".into(), 1800)]),
        trace_ages: HashMap::from([("brf_quiet".into(), 700)]),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::new(),
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(reaped, 1, "one stale-trace orphan reaped");

    let pushed = sink.pushed.lock().await.clone();
    assert_eq!(pushed.len(), 1, "exactly one event pushed");
    assert_eq!(pushed[0].0, BriefId("brf_quiet".into()));
    assert!(
        matches!(pushed[0].1, BriefEvent::BudgetExhausted),
        "stale-trace path reuses BudgetExhausted"
    );

    let killed = sink.killed.lock().await.clone();
    assert_eq!(killed, vec![BriefId("brf_quiet".into())]);
}

#[tokio::test]
async fn tick_does_not_reap_pr_tracking_on_stale_trace() {
    // #1386: a Walking{PrTracking} brief is CI-watching — trace-quiet by
    // nature. 60s old (well within the 1800s wall-clock budget) but trace
    // silent 700s (past the 600s threshold). The stale-trace sweep must NOT
    // reap it through `tick` while CI is still pending.
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record(
            "brf_pr_watch",
            BriefState::Walking {
                node_id: NodeId("ci-watcher-agentry".into()),
                evidence: std::collections::BTreeMap::new(),
                run_data: RunData::PrTracking {
                    pr_number: 7,
                    head_sha: "abc".into(),
                },
                retry: fresh_retry(),
                prior_round_findings: vec![],
                waived_findings: vec![],
            },
            now_secs - 60,
        )],
        budgets: HashMap::from([("brf_pr_watch".into(), 1800)]),
        trace_ages: HashMap::from([("brf_pr_watch".into(), 700)]),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::new(),
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(reaped, 0, "PrTracking must not be reaped on stale trace");
    assert!(sink.pushed.lock().await.is_empty(), "no event pushed");
    assert!(sink.killed.lock().await.is_empty(), "no container killed");
}

#[tokio::test]
async fn tick_reaps_pr_tracking_when_wall_clock_budget_exceeded() {
    // #1386 safety backstop: the trace-quiet exemption must NOT make a
    // PrTracking brief immortal. 1801s old against an 1800s budget — the
    // wall-clock `is_orphan` path fires regardless of trace silence.
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record(
            "brf_pr_expired",
            BriefState::Walking {
                node_id: NodeId("ci-watcher-agentry".into()),
                evidence: std::collections::BTreeMap::new(),
                run_data: RunData::PrTracking {
                    pr_number: 7,
                    head_sha: "abc".into(),
                },
                retry: fresh_retry(),
                prior_round_findings: vec![],
                waived_findings: vec![],
            },
            now_secs - 1801,
        )],
        budgets: HashMap::from([("brf_pr_expired".into(), 1800)]),
        trace_ages: HashMap::from([("brf_pr_expired".into(), 700)]),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::new(),
    };
    let mut sink = MockSink::default();

    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(
        reaped, 1,
        "PrTracking past wall-clock budget must be reaped"
    );
    let pushed = sink.pushed.lock().await.clone();
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].0, BriefId("brf_pr_expired".into()));
    assert!(
        matches!(pushed[0].1, BriefEvent::BudgetExhausted),
        "wall-clock backstop reuses BudgetExhausted"
    );
}

#[tokio::test]
async fn tick_writes_terminal_state_directly_for_wall_clock_orphan() {
    // #1386 / #1261: the reaper must write terminal :state DIRECTLY (via
    // terminate_orphan) — not ONLY XADD BudgetExhausted to the trace stream —
    // so a dead projector_task cannot leave the brief stuck Walking, holding
    // its project permit (the intake-deadlock root cause).
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record("brf_expired", walking_coder("c"), now_secs - 1801)],
        budgets: HashMap::from([("brf_expired".into(), 1800)]),
        trace_ages: HashMap::new(),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::new(),
    };
    let mut sink = MockSink::default();
    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(reaped, 1);
    let terminated = sink.terminated.lock().await.clone();
    assert_eq!(
        terminated.len(),
        1,
        "wall-clock orphan must write terminal :state directly"
    );
    assert_eq!(terminated[0].0, BriefId("brf_expired".into()));
    assert!(matches!(terminated[0].1, Reason::BudgetExhausted));
}

#[tokio::test]
async fn tick_writes_terminal_state_directly_for_stale_trace_orphan() {
    // #1386 / #1261: same direct-write requirement on the stale-trace branch.
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record("brf_quiet", walking_coder("c"), now_secs - 60)],
        budgets: HashMap::from([("brf_quiet".into(), 1800)]),
        trace_ages: HashMap::from([("brf_quiet".into(), 700)]),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::new(),
    };
    let mut sink = MockSink::default();
    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(reaped, 1);
    let terminated = sink.terminated.lock().await.clone();
    assert_eq!(
        terminated.len(),
        1,
        "stale-trace orphan must write terminal :state directly"
    );
    assert_eq!(terminated[0].0, BriefId("brf_quiet".into()));
    assert!(matches!(terminated[0].1, Reason::BudgetExhausted));
}

// ---------------------------------------------------------------------------
// is_no_state_orphan — no-state-orphan probe boundary table
// ---------------------------------------------------------------------------

#[test]
fn is_no_state_orphan_fires_when_above_threshold() {
    assert!(is_no_state_orphan(3601, 3600));
}

#[test]
fn is_no_state_orphan_false_when_under_threshold() {
    // The live-intake race guard: a body whose trace is younger than
    // the threshold is left alone.
    assert!(!is_no_state_orphan(3599, 3600));
    assert!(!is_no_state_orphan(3600, 3600));
}

// ---------------------------------------------------------------------------
// reap_no_state_orphans — third sweep, distinct from state-based sweeps
// ---------------------------------------------------------------------------

#[tokio::test]
async fn reap_no_state_orphans_deletes_orphan_past_threshold() {
    // A :body with no :state whose trace last fired well past the 1h
    // threshold — swept, and the residual keys deleted.
    let mut inv = MockInventory {
        no_state_orphan_ids: vec!["brf_orphan".into()],
        trace_ages: HashMap::from([("brf_orphan".into(), NO_STATE_ORPHAN_THRESHOLD_SECONDS + 1)]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::reap_no_state_orphans(
        &mut inv,
        &mut sink,
        ts(1_000_000),
        NO_STATE_ORPHAN_THRESHOLD_SECONDS,
    )
    .await
    .expect("reap");
    assert_eq!(reaped, 1);

    let deleted = sink.deleted.lock().await.clone();
    assert_eq!(deleted, vec![BriefId("brf_orphan".into())]);
}

#[tokio::test]
async fn reap_no_state_orphans_skips_orphan_under_threshold() {
    // The live-intake race guard: a :body just written, trace age well
    // under the threshold — NOT swept, nothing deleted.
    let mut inv = MockInventory {
        no_state_orphan_ids: vec!["brf_live_intake".into()],
        trace_ages: HashMap::from([("brf_live_intake".into(), 10)]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::reap_no_state_orphans(
        &mut inv,
        &mut sink,
        ts(1_000_000),
        NO_STATE_ORPHAN_THRESHOLD_SECONDS,
    )
    .await
    .expect("reap");
    assert_eq!(reaped, 0);
    assert!(sink.deleted.lock().await.is_empty());
}

#[tokio::test]
async fn reap_no_state_orphans_skips_freshly_written_body_with_no_trace_events() {
    // The live-intake race guard on the no-trace path: a :body just
    // written (body age 10s) with no :state and no :trace events yet —
    // its :body could be projected to a :state any moment. With no
    // trace age, the body-age fallback proves it is young, so it is
    // NOT swept and nothing is deleted.
    let mut inv = MockInventory {
        no_state_orphan_ids: vec!["brf_in_flight".into()],
        body_ages: HashMap::from([("brf_in_flight".into(), 10)]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::reap_no_state_orphans(
        &mut inv,
        &mut sink,
        ts(1_000_000),
        NO_STATE_ORPHAN_THRESHOLD_SECONDS,
    )
    .await
    .expect("reap");
    assert_eq!(reaped, 0);
    assert!(sink.deleted.lock().await.is_empty());
}

#[tokio::test]
async fn reap_no_state_orphans_deletes_no_trace_body_once_body_age_past_threshold() {
    // A :body with no :state and no :trace events whose own write age
    // is well past the threshold — the body-age fallback proves it is
    // old (not a live intake), so it is swept and its residual keys
    // deleted.
    let mut inv = MockInventory {
        no_state_orphan_ids: vec!["brf_dead".into()],
        body_ages: HashMap::from([("brf_dead".into(), NO_STATE_ORPHAN_THRESHOLD_SECONDS + 1)]),
        ..Default::default()
    };
    let mut sink = MockSink::default();

    let reaped = reaper::reap_no_state_orphans(
        &mut inv,
        &mut sink,
        ts(1_000_000),
        NO_STATE_ORPHAN_THRESHOLD_SECONDS,
    )
    .await
    .expect("reap");
    assert_eq!(reaped, 1);

    let deleted = sink.deleted.lock().await.clone();
    assert_eq!(deleted, vec![BriefId("brf_dead".into())]);
}

// ---------------------------------------------------------------------------
// is_container_orphan — container-orphan probe boundary table (#520)
// ---------------------------------------------------------------------------

#[test]
fn is_container_orphan_fires_on_gone_container_and_quiet_trace() {
    // corner (d): coder container gone + trace quiet past the window.
    let r = record("brf_d", walking_coder("c"), 0);
    assert!(is_container_orphan(
        &r,
        ContainerLiveness::Gone,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS + 1,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
    ));
}

#[test]
fn is_container_orphan_false_when_liveness_uncertain() {
    // #1559: a flaky `podman ps` (non-zero exit / spawn failure) is
    // `Uncertain`, not `Gone` — the reaper must NOT reap a coder it merely
    // failed to find, even gone-looking + long-quiet. This is the regression
    // guard for the three live coders SIGKILLed 5–8 min into a 1200 s budget.
    let r = record("brf_uncertain", walking_coder("c"), 0);
    assert!(!is_container_orphan(
        &r,
        ContainerLiveness::Uncertain,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS + 999,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
    ));
}

#[test]
fn is_container_orphan_false_when_container_alive() {
    // corners (a)/(c): an alive container is never a container-orphan, even
    // with a long-quiet trace — that case is the stale-trace sweep's job.
    let r = record("brf_ac", walking_coder("c"), 0);
    assert!(!is_container_orphan(
        &r,
        ContainerLiveness::Alive,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS + 999,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
    ));
}

#[test]
fn is_container_orphan_false_when_trace_still_fresh() {
    // corner (b): container gone but trace fresh (exactly at the window —
    // strict greater-than means NOT quiet); a terminal event may be landing.
    let r = record("brf_b", walking_coder("c"), 0);
    assert!(!is_container_orphan(
        &r,
        ContainerLiveness::Gone,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
    ));
}

#[test]
fn is_container_orphan_false_without_agent_id() {
    // a stateless walk references no container — never a *container* orphan
    // even gone+quiet; the wall-clock / stale-trace sweeps cover it.
    let r = record(
        "brf_stateless",
        walking_stateless("ac-verifier-claude-agentry"),
        0,
    );
    assert!(!is_container_orphan(
        &r,
        ContainerLiveness::Gone,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS + 1,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
    ));
}

#[test]
fn is_container_orphan_false_for_terminal() {
    let shipped = record("brf_shipped", BriefState::Shipped, 0);
    assert!(!is_container_orphan(
        &shipped,
        ContainerLiveness::Gone,
        9_999,
        CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS,
    ));
}

// ---------------------------------------------------------------------------
// ContainerLiveness::from_ps_probe — the #1559 fail-closed classifier
// ---------------------------------------------------------------------------

#[test]
fn ps_probe_clean_exit_is_authoritative() {
    // A clean `podman ps`: listed => Alive, empty => Gone. Only these two
    // are reapable inputs, and only Gone is reapable.
    assert_eq!(
        ContainerLiveness::from_ps_probe(true, true, true),
        ContainerLiveness::Alive
    );
    assert_eq!(
        ContainerLiveness::from_ps_probe(true, true, false),
        ContainerLiveness::Gone
    );
    assert!(!ContainerLiveness::Alive.reapable());
    assert!(ContainerLiveness::Gone.reapable());
}

#[test]
fn ps_probe_failure_is_uncertain_not_gone() {
    // #1559 core: a non-zero exit or a spawn failure must NOT be read as
    // "gone". Both classify Uncertain, which is not reapable — so a flaky
    // probe under host load can never SIGKILL a live, under-budget coder.
    assert_eq!(
        ContainerLiveness::from_ps_probe(true, false, false),
        ContainerLiveness::Uncertain
    );
    assert_eq!(
        ContainerLiveness::from_ps_probe(true, false, true),
        ContainerLiveness::Uncertain
    );
    assert_eq!(
        ContainerLiveness::from_ps_probe(false, false, false),
        ContainerLiveness::Uncertain
    );
    assert!(!ContainerLiveness::Uncertain.reapable());
}

// ---------------------------------------------------------------------------
// reaper::tick — container-orphan four corners, end-to-end (#520)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn tick_container_gone_trace_quiet_fires_immediately() {
    // corner (d): coder container gone, trace quiet 120s — past the 60s
    // container window but well under the 600s stale-trace threshold and the
    // 1800s wall-clock budget. The container probe must fire THIS tick rather
    // than waiting for stale-trace.
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record(
            "brf_gone",
            walking_coder("agent_gone"),
            now_secs - 120,
        )],
        budgets: HashMap::from([("brf_gone".into(), 1800)]),
        trace_ages: HashMap::from([("brf_gone".into(), 120)]),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::from([("agent_gone".into(), false)]),
    };
    let mut sink = MockSink::default();
    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(reaped, 1, "container-gone + trace-quiet must fire");
    let pushed = sink.pushed.lock().await.clone();
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].0, BriefId("brf_gone".into()));
    assert!(matches!(pushed[0].1, BriefEvent::BudgetExhausted));
    let terminated = sink.terminated.lock().await.clone();
    assert_eq!(terminated.len(), 1, "writes terminal :state directly");
    assert_eq!(
        sink.killed.lock().await.clone(),
        vec![BriefId("brf_gone".into())]
    );
}

#[tokio::test]
async fn tick_container_alive_trace_quiet_does_not_fire_before_stale_threshold() {
    // corner (c): container alive, trace quiet 120s — under the 600s
    // stale-trace threshold. A slow cargo build, not a dead process: NO fire.
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record(
            "brf_building",
            walking_coder("agent_live"),
            now_secs - 120,
        )],
        budgets: HashMap::from([("brf_building".into(), 1800)]),
        trace_ages: HashMap::from([("brf_building".into(), 120)]),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::from([("agent_live".into(), true)]),
    };
    let mut sink = MockSink::default();
    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(
        reaped, 0,
        "alive container under stale threshold must not fire"
    );
    assert!(sink.pushed.lock().await.is_empty());
    assert!(sink.killed.lock().await.is_empty());
}

#[tokio::test]
async fn tick_container_gone_trace_active_does_not_fire() {
    // corner (b): container gone but trace fresh (30s < 60s window) — a
    // terminal event may still be landing, so do not fire this tick.
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record(
            "brf_landing",
            walking_coder("agent_gone"),
            now_secs - 30,
        )],
        budgets: HashMap::from([("brf_landing".into(), 1800)]),
        trace_ages: HashMap::from([("brf_landing".into(), 30)]),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::from([("agent_gone".into(), false)]),
    };
    let mut sink = MockSink::default();
    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(reaped, 0, "container gone but trace fresh must not fire");
    assert!(sink.pushed.lock().await.is_empty());
    assert!(sink.killed.lock().await.is_empty());
}

#[tokio::test]
async fn tick_container_alive_trace_active_does_not_fire() {
    // corner (a): healthy — container alive, trace active. No fire.
    let now_secs: i64 = 10_000;
    let mut inv = MockInventory {
        records: vec![record(
            "brf_healthy",
            walking_coder("agent_live"),
            now_secs - 10,
        )],
        budgets: HashMap::from([("brf_healthy".into(), 1800)]),
        trace_ages: HashMap::from([("brf_healthy".into(), 10)]),
        body_ages: HashMap::new(),
        no_state_orphan_ids: Vec::new(),
        containers_alive: HashMap::from([("agent_live".into(), true)]),
    };
    let mut sink = MockSink::default();
    let reaped = reaper::tick(
        &mut inv,
        &mut sink,
        DEFAULT_WALL_CLOCK_SECONDS,
        ts(now_secs),
    )
    .await
    .expect("tick");
    assert_eq!(reaped, 0, "healthy brief must not fire");
    assert!(sink.pushed.lock().await.is_empty());
    assert!(sink.killed.lock().await.is_empty());
}
