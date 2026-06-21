//! Tests pinning the ra-query member infra-blocker surfacing contract.
//!
//! Per `specs/concepts/spawner.md #### MemberUnavailable`:
//!   INV-spawner-member-unavailable: member readiness/spawn failure yields a
//!   budget-neutral InfraBlocker terminal — an infra_blocker event and NO coder
//!   pass (INV-InfraBlockerNoBump per `brief_retry_budget.md`).
//!
//! Two-tier test pair (mirrors `recon_block_events.rs` + `surface_recon_block.rs`):
//! - Pure-seam (no Redis): pins the event shape emitted by
//!   `member_infra_blocker_trace_events`.
//! - Redis integration: drives `surface_member_infra_blocker` end-to-end;
//!   skips cleanly without Redis.

use orchestrator_runtime::executor::localpodman::{
    member_infra_blocker_trace_events, surface_member_infra_blocker,
};
use orchestrator_types::{BriefId, EventKind, EventVerdict, VerdictKind};

// ─── Pure (no Redis) ────────────────────────────────────────────────────────

#[test]
fn infra_blocker_events_no_spawned_no_rework_needed() {
    let detail = "ra-query member `podman run` exited 125 for agentry-raq-brf_test";
    let events = member_infra_blocker_trace_events(detail);

    // Exactly one event — the InfraBlocker advisory.
    assert_eq!(
        events.len(),
        1,
        "member infra_blocker path must emit exactly one trace event (InfraBlocker)"
    );

    // The single event is InfraBlocker carrying the error detail verbatim.
    match &events[0].kind {
        EventKind::InfraBlocker { detail: got } => {
            assert_eq!(
                got.as_str(),
                detail,
                "InfraBlocker detail must carry the member error verbatim"
            );
        }
        other => panic!(
            "member infra_blocker trace event must be EventKind::InfraBlocker; got {other:?}"
        ),
    }

    // No spawned event — coder pass must never start.
    let has_spawned = events.iter().any(|e| {
        if let EventKind::Event { payload } = &e.kind {
            payload
                .get("agent_event")
                .and_then(serde_json::Value::as_str)
                == Some("spawned")
        } else {
            false
        }
    });
    assert!(
        !has_spawned,
        "member infra_blocker must NOT emit a spawned event — coder pass must not start"
    );

    // No Done(ReworkNeeded) — budget-neutral, not a retry-consuming rework
    // (INV-InfraBlockerNoBump).
    let has_rework_done = events.iter().any(|e| {
        matches!(
            e.kind,
            EventKind::Done {
                verdict: EventVerdict::ReworkNeeded,
                ..
            }
        )
    });
    assert!(
        !has_rework_done,
        "member infra_blocker must NOT emit Done(ReworkNeeded) — INV-InfraBlockerNoBump"
    );
}

// ─── Redis integration ───────────────────────────────────────────────────────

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

fn fresh_brief_id() -> BriefId {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    BriefId(format!("test_sib_{}_{}", std::process::id(), nanos))
}

fn fresh_agent_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    format!("agt_sib_{}_{}", std::process::id(), nanos)
}

async fn cleanup(conn: &mut redis::aio::ConnectionManager, brief_id: &str) {
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(format!("agentry:brief:{brief_id}:trace"))
        .query_async(conn)
        .await;
}

#[tokio::test]
async fn surface_member_infra_blocker_emits_infra_blocker_and_failed_verdict() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping surface_member_infra_blocker test");
        return;
    };
    let mut conn = open_conn(&url).await;

    let brief_id = fresh_brief_id();
    let agent_id = fresh_agent_id();
    let detail = "ra-query member not ready at 127.0.0.1:12345 after 30s";

    let trace_writer_factory: orchestrator_runtime::spawner::TraceWriterFactory =
        std::sync::Arc::new(|conn| {
            Box::new(orchestrator_runtime::lifecycle_redis::RedisTraceWriter::new(conn))
                as Box<dyn orchestrator_types::TraceWriter + Send>
        });
    let outcome = surface_member_infra_blocker(
        &brief_id,
        &agent_id,
        detail,
        &mut conn,
        &trace_writer_factory,
    )
    .await;

    let trace_events: Vec<orchestrator_types::Event> = orchestrator_infra::redis_io::xrange(
        &mut conn,
        &format!("agentry:brief:{}:trace", brief_id.0),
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

    cleanup(&mut conn, &brief_id.0).await;

    // Assert 1: verdict is VerdictKind::Failed (NOT ReworkNeeded) —
    // budget-neutral (INV-InfraBlockerNoBump).
    assert!(
        matches!(outcome.verdict.kind, VerdictKind::Failed),
        "member infra_blocker outcome must be VerdictKind::Failed (not ReworkNeeded); \
         got {:?}",
        outcome.verdict.kind
    );

    // Assert 2: trace has exactly one InfraBlocker event.
    let infra_blocker_count = trace_events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::InfraBlocker { .. }))
        .count();
    assert_eq!(
        infra_blocker_count, 1,
        "member infra_blocker must emit exactly one InfraBlocker trace event; \
         trace contained {infra_blocker_count}"
    );

    // Assert 3: no spawned event — coder pass never started.
    let has_spawned = trace_events.iter().any(|e| {
        if let EventKind::Event { payload } = &e.kind {
            payload
                .get("agent_event")
                .and_then(serde_json::Value::as_str)
                == Some("spawned")
        } else {
            false
        }
    });
    assert!(
        !has_spawned,
        "member infra_blocker must NOT emit a spawned event — coder pass must not start"
    );
}
