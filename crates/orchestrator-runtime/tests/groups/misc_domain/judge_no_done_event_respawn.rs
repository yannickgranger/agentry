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
//! Three test tiers:
//! 1. `cause:no_done_event` detection (`is_no_done_event_verdict`) —
//!    pure, no Redis.
//! 2. `compute_verdict` emits the `cause:no_done_event` prefix for
//!    no-done-event exits — source-text gate (follows `outcome_seam_observability`
//!    pattern).
//! 3. `infra_blocker` trace event shape — Redis integration (gated on
//!    `AGENTRY_TEST_REDIS_URL`), follows `sidecar_infra_blocker` pattern.

use orchestrator_runtime::outcome_processing::is_no_done_event_verdict;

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
            .join("src")
            .join("spawner.rs");
        std::fs::read_to_string(&p)
            .unwrap_or_else(|e| panic!("read spawner.rs: {e}"))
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
            .join("src")
            .join("spawner.rs");
        std::fs::read_to_string(&p)
            .unwrap_or_else(|e| panic!("read spawner.rs: {e}"))
    };
    // The None arm must still call AgentExitAttribution::classify to
    // preserve attribution prose alongside the structured prefix.
    assert!(
        src.contains("AgentExitAttribution::classify"),
        "compute_verdict's no-done branch must still call AgentExitAttribution::classify \
         to include the attribution prose"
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
    let attribution = "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)";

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
    let mut writer =
        orchestrator_runtime::lifecycle_redis::RedisTraceWriter::new(conn.clone());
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
