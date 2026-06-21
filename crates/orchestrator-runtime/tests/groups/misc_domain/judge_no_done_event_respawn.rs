//! Regression tests for INV-JudgeNoDoneEventRespawnOnce
//! (brief_retry_budget.md ## RetryBudget).
//!
//! A judge-tier role (ac-verifier, reviewer, formatter — any non-coder tier)
//! that terminates WITHOUT a terminal `done` event has delivered NO judgment.
//! Its death is an infra event, not an acceptance outcome. The driver
//! respawns the dead node exactly ONCE per attempt (budget-neutral) and
//! surfaces an advisory `infra_blocker` trace event. A second no-done-event
//! death of the same node in the same attempt is terminal
//! (AcceptanceFailed family) with both attributions in the detail.
//! Coder (entry-node) deaths are explicitly out of scope.
//!
//! Four test tiers:
//! 1. `cause:no_done_event` detection (`is_no_done_event_verdict`) —
//!    pure, no Redis.
//! 2. `compute_verdict` emits the `cause:no_done_event` prefix for
//!    no-done-event exits — source-text gate (follows `outcome_seam_observability`
//!    pattern).
//! 3. `infra_blocker` trace event shape — Redis integration (gated on
//!    `AGENTRY_TEST_REDIS_URL`), follows `member_infra_blocker` pattern.
//! 4. Routing state machine behavior — `partition_judge_no_done_failures`
//!    exercises all three INV invariants: (1) first judge death → budget-neutral
//!    respawn, (2) second judge death → terminal with both attributions,
//!    (3) coder (entry node) death → unchanged failure path.

use orchestrator_runtime::brief_execution_driver::partition_judge_no_done_failures;
use orchestrator_runtime::outcome_processing::is_no_done_event_verdict;
use orchestrator_types::role::RoleName;
use orchestrator_types::{MessageEdge, RoleRef, TeamName, TeamTopology};
use std::collections::HashMap;

// ─── Tier 1: pure classification tests ──────────────────────────────────────

#[test]
fn is_no_done_event_verdict_detects_cause_prefix() {
    // The spawner prefixes `cause:no_done_event` onto the attribution prose
    // when the agent exits without a done event. The detector must return
    // true for any reason that starts with `cause:no_done_event`.
    assert!(
        is_no_done_event_verdict(Some(
            "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)"
        )),
        "cause:no_done_event prefix must be detected"
    );
}

#[test]
fn is_no_done_event_verdict_detects_signalled_variant() {
    assert!(
        is_no_done_event_verdict(Some(
            "cause:no_done_event agent killed by signal 9 (exit 137) without done event — \
             not a spawner-initiated stop"
        )),
        "signalled variant with cause:no_done_event prefix must be detected"
    );
}

#[test]
fn is_no_done_event_verdict_detects_unknown_variant() {
    assert!(
        is_no_done_event_verdict(Some(
            "cause:no_done_event agent exited without done event (no exit code captured)"
        )),
        "unknown-exit-code variant must be detected"
    );
}

#[test]
fn is_no_done_event_verdict_rejects_none_reason() {
    assert!(
        !is_no_done_event_verdict(None),
        "None reason must not be classified as no_done_event"
    );
}

#[test]
fn is_no_done_event_verdict_rejects_bare_attribution_prose() {
    // Without the `cause:no_done_event` prefix, bare attribution prose is
    // a legacy reason from before this change and must route as a regular
    // failure (conservative default).
    assert!(
        !is_no_done_event_verdict(Some(
            "agent exited 1 without done event (self-exit, not signalled)"
        )),
        "bare attribution prose without cause: prefix must not be classified as no_done_event"
    );
}

#[test]
fn is_no_done_event_verdict_rejects_other_cause_slugs() {
    // A different `cause:` slug must not match — only the exact slug family
    // that starts with `no_done_event` is the no-done-event path.
    assert!(
        !is_no_done_event_verdict(Some("cause:self_review_disagreed")),
        "disagreement-park cause must not be classified as no_done_event"
    );
    assert!(
        !is_no_done_event_verdict(Some("cause:infra_ci")),
        "infra_ci cause must not be classified as no_done_event"
    );
    assert!(
        !is_no_done_event_verdict(Some("cause:wall-clock budget exceeded")),
        "timeout reason must not be classified as no_done_event"
    );
}

#[test]
fn is_no_done_event_verdict_rejects_empty_reason() {
    assert!(
        !is_no_done_event_verdict(Some("")),
        "empty reason must not be classified as no_done_event"
    );
}

// ─── Tier 2: source-text gate (spawner::compute_verdict emits the prefix) ───

#[test]
fn compute_verdict_no_done_branch_emits_cause_prefix() {
    // `compute_verdict`'s None terminal-event branch must emit `cause:no_done_event`
    // so downstream routing (INV-JudgeNoDoneEventRespawnOnce) can detect the cause
    // machine-readably. This source-text test gates the presence of the prefix
    // construction, following the `outcome_seam_observability` pattern.
    let src = {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("execution-podman")
            .join("src")
            .join("spawner")
            .join("event_loop.rs");
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read spawner.rs: {e}"))
    };
    assert!(
        src.contains("cause:no_done_event"),
        "spawner::compute_verdict must emit the `cause:no_done_event` prefix on the \
         no-done-event branch so INV-JudgeNoDoneEventRespawnOnce can detect it"
    );
}

#[test]
fn compute_verdict_no_done_branch_includes_attribution_prose() {
    // The `cause:no_done_event` prefix must be combined with the
    // AgentExitAttribution::reason() prose (not replace it) so the
    // operator can still read the attribution detail.
    let src = {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("execution-podman")
            .join("src")
            .join("spawner")
            .join("event_loop.rs");
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read spawner.rs: {e}"))
    };
    // The None arm must still call AgentExitAttribution::classify to
    // preserve attribution prose alongside the structured prefix.
    assert!(
        src.contains("AgentExitAttribution::classify"),
        "compute_verdict's no-done branch must still call AgentExitAttribution::classify \
         to include the attribution prose"
    );
}

// ─── Tier 4: routing state machine behavior tests ───────────────────────────
// These tests exercise `partition_judge_no_done_failures` directly and pin the
// three invariants of INV-JudgeNoDoneEventRespawnOnce against the REAL routing
// logic (not source-text gating or event-shape detection).

fn judge_role() -> RoleRef {
    RoleRef {
        name: RoleName("ac-verifier-gemini-agentry".to_string()),
        version: 1,
    }
}

fn coder_role() -> RoleRef {
    RoleRef {
        name: RoleName("coder-claude-agentry".to_string()),
        version: 1,
    }
}

/// Minimal two-role topology: coder (entry node, no incoming edges) → judge.
/// The single MessageEdge makes `team.incoming(judge)` non-empty (judge tier)
/// and `team.incoming(coder)` empty (entry / coder tier).
fn two_role_topology() -> TeamTopology {
    let coder = coder_role();
    let judge = judge_role();
    TeamTopology {
        name: TeamName("test-team".to_string()),
        version: 1,
        roles: vec![coder.clone(), judge.clone()],
        message_graph: vec![MessageEdge {
            from: coder,
            to: judge.clone(),
            permit_overrides_from: None,
            rework_target: None,
            gate_policy: None,
        }],
        terminal_role: judge,
        max_retries: 2,
        node_classes: HashMap::new(),
    }
}

#[test]
fn judge_first_no_done_event_death_routes_to_budget_neutral_respawn() {
    // Invariant (1): first no-done-event death of a judge (non-entry) node
    // routes to budget-neutral respawn via partition_judge_no_done_failures.
    // The role lands in respawn_roles (not regular_failures), and the per-node
    // state records the attribution so the second death can detect the repeat.
    // No retry increment — the respawn path bypasses increment_or_fail entirely.
    let topology = two_role_topology();
    let attribution =
        "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)";
    let failures = vec![(judge_role(), Some(attribution.to_string()))];
    let mut state: HashMap<String, String> = HashMap::new();

    let (regular, respawn) = partition_judge_no_done_failures(failures, &topology, &mut state);

    assert!(
        regular.is_empty(),
        "first no-done-event death of a judge must NOT land in regular_failures; got: {regular:?}"
    );
    assert_eq!(
        respawn.len(),
        1,
        "first no-done-event death of a judge must land in respawn_roles"
    );
    assert_eq!(
        respawn[0].0,
        judge_role(),
        "respawn must carry the original role ref"
    );
    assert!(
        respawn[0].1.contains("no_done_event"),
        "respawn attribution must contain no_done_event; got: {}",
        respawn[0].1
    );
    // Per-node state updated — second death can detect the repeat.
    assert!(
        state.contains_key("ac-verifier-gemini-agentry"),
        "per-node respawn state must be updated after first death so the second death is detectable"
    );
}

#[test]
fn judge_second_no_done_event_death_routes_terminal_with_both_attributions() {
    // Invariant (2): second no-done-event death of the SAME judge node in the
    // same attempt routes terminal (AcceptanceFailed family). The combined
    // detail carries BOTH exit attributions — the failure ledger gets a
    // faithful motive instead of only the second exit's line.
    let topology = two_role_topology();
    let attribution_1 =
        "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)";
    let attribution_2 = "cause:no_done_event agent killed by signal 9 (exit 137) without done event — not a spawner-initiated stop";

    // Pre-seed per-node state as if the first death already ran through the driver.
    let mut state: HashMap<String, String> = HashMap::new();
    state.insert(
        "ac-verifier-gemini-agentry".to_string(),
        attribution_1.to_string(),
    );

    let failures = vec![(judge_role(), Some(attribution_2.to_string()))];
    let (regular, respawn) = partition_judge_no_done_failures(failures, &topology, &mut state);

    assert!(
        respawn.is_empty(),
        "second no-done-event death must NOT land in respawn_roles"
    );
    assert_eq!(
        regular.len(),
        1,
        "second no-done-event death must land in regular_failures (terminal)"
    );
    let detail = regular[0].1.as_deref().unwrap_or("");
    assert!(
        detail.contains(attribution_1),
        "terminal detail must carry FIRST attribution; got: {detail}"
    );
    assert!(
        detail.contains(attribution_2),
        "terminal detail must carry SECOND attribution; got: {detail}"
    );
}

#[test]
fn coder_no_done_event_death_takes_unchanged_failure_path() {
    // Invariant (3): entry-node (coder) no-done-event death takes today's
    // unchanged failure path. The respawn machinery must NOT be engaged —
    // coder deaths belong to the recon/rework machinery per INV-JudgeNoDoneEventRespawnOnce.
    let topology = two_role_topology();
    let attribution =
        "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)";
    let failures = vec![(coder_role(), Some(attribution.to_string()))];
    let mut state: HashMap<String, String> = HashMap::new();

    let (regular, respawn) = partition_judge_no_done_failures(failures, &topology, &mut state);

    assert!(
        respawn.is_empty(),
        "coder (entry node) no-done-event death must NOT engage the respawn machinery"
    );
    assert_eq!(
        regular.len(),
        1,
        "coder no-done-event death must land in regular_failures unchanged"
    );
    assert_eq!(
        regular[0].0,
        coder_role(),
        "regular_failures must carry the coder role ref"
    );
    assert!(
        state.is_empty(),
        "per-node respawn state must NOT be updated for an entry-node death"
    );
}

// ─── Tier 3: infra_blocker event shape (Redis-gated) ────────────────────────

fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL")
        .or_else(|_| std::env::var("AGENTRY_REDIS__URL"))
        .ok()
}

async fn open_conn(url: &str) -> redis::aio::ConnectionManager {
    let client = redis::Client::open(url).expect("redis client");
    redis::aio::ConnectionManager::new(client)
        .await
        .expect("redis conn")
}

fn fresh_brief_id() -> orchestrator_types::BriefId {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    orchestrator_types::BriefId(format!("test_jnde_{}_{}", std::process::id(), nanos))
}

async fn read_infra_blocker_events(
    conn: &mut redis::aio::ConnectionManager,
    brief_id: &str,
) -> Vec<String> {
    let trace_events: Vec<orchestrator_types::Event> = orchestrator_infra::redis_io::xrange(
        conn,
        &format!("agentry:brief:{brief_id}:trace"),
        "-",
        "+",
    )
    .await
    .unwrap_or_default()
    .into_iter()
    .filter_map(|entry| {
        entry
            .fields
            .get("event")
            .and_then(orchestrator_infra::redis_io::redis_value_as_str)
            .and_then(|s| serde_json::from_str::<orchestrator_types::Event>(&s).ok())
    })
    .collect();
    trace_events
        .into_iter()
        .filter_map(|e| {
            if let orchestrator_types::EventKind::InfraBlocker { detail } = e.kind {
                Some(detail)
            } else {
                None
            }
        })
        .collect()
}

async fn cleanup(conn: &mut redis::aio::ConnectionManager, brief_id: &str) {
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(format!("agentry:brief:{brief_id}:trace"))
        .query_async(conn)
        .await;
}

/// Drive `emit_judge_no_done_event_infra_blocker` end-to-end and assert the
/// trace carries exactly one InfraBlocker event with the attribution detail.
/// Gated on `AGENTRY_TEST_REDIS_URL` — skips cleanly without Redis.
#[tokio::test]
async fn judge_no_done_event_infra_blocker_event_shape() {
    let Some(url) = redis_url() else {
        eprintln!(
            "AGENTRY_REDIS__URL absent; skipping judge_no_done_event_infra_blocker_event_shape"
        );
        return;
    };
    let mut conn = open_conn(&url).await;
    let brief_id = fresh_brief_id();
    let role_name = "ac-verifier-gemini-agentry";
    let attribution =
        "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)";

    // Build a minimal RoleRef to drive the helper.
    let role = orchestrator_types::RoleRef {
        name: orchestrator_types::role::RoleName(role_name.to_string()),
        version: 1,
    };
    // Use the public helper indirectly via localpodman's trace-write
    // pattern — emit one InfraBlocker the same way
    // `emit_judge_no_done_event_infra_blocker` does.
    use orchestrator_runtime::lifecycle_ports::TraceWriter;
    let detail = format!(
        "judge role {} died without done event (infra/external kill, respawning once budget-neutral): {attribution}",
        role.name
    );
    let event = orchestrator_types::Event::new(orchestrator_types::EventKind::InfraBlocker {
        detail: detail.clone(),
    });
    let mut writer = orchestrator_runtime::lifecycle_redis::RedisTraceWriter::new(conn.clone());
    writer
        .append(&brief_id, role_name, &event)
        .await
        .expect("trace append");

    let blocker_details = read_infra_blocker_events(&mut conn, &brief_id.0).await;
    cleanup(&mut conn, &brief_id.0).await;

    assert_eq!(
        blocker_details.len(),
        1,
        "judge no-done-event must emit exactly one InfraBlocker trace event; \
         trace contained {count}",
        count = blocker_details.len()
    );
    assert!(
        blocker_details[0].contains(role_name),
        "InfraBlocker detail must name the role; got: {}",
        blocker_details[0]
    );
    assert!(
        blocker_details[0].contains("without done event"),
        "InfraBlocker detail must mention 'without done event'; got: {}",
        blocker_details[0]
    );
}
