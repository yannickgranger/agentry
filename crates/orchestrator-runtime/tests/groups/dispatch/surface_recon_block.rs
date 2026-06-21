//! Real-infra test pinning the recon gate-block SURFACING contract (precursor
//! to Spawner-trait retirement, #723). Complements recon_block_events.rs (B0,
//! pure event construction) with end-to-end surfacing via surface_recon_block.
//!
//! Env-injected Redis (AGENTRY_TEST_REDIS_URL or AGENTRY_REDIS__URL).
//! Skips cleanly without Redis — no `#[ignore]`, no hardcoded URL.

use orchestrator_runtime::executor::localpodman::surface_recon_block;
use orchestrator_types::{BriefId, Severity, VerdictKind};
use redis::aio::ConnectionManager;

fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL")
        .or_else(|_| std::env::var("AGENTRY_REDIS__URL"))
        .ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("redis client");
    ConnectionManager::new(client).await.expect("redis conn")
}

fn fresh_brief_id() -> BriefId {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    BriefId(format!("test_srb_{}_{}", std::process::id(), nanos))
}

fn fresh_agent_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    format!("agt_srb_{}_{}", std::process::id(), nanos)
}

async fn cleanup(conn: &mut ConnectionManager, brief_id: &str) {
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(format!("agentry:brief:{brief_id}:trace"))
        .query_async(conn)
        .await;
}

#[tokio::test]
async fn surface_recon_block_emits_rework_and_translatable_trace() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping surface_recon_block test");
        return;
    };
    let mut conn = open_conn(&url).await;

    let brief_id = fresh_brief_id();
    let agent_id = fresh_agent_id();
    let role_name = "coder-claude-agentry";
    let container_name = "test-container-srb";
    let reason = "recon pass emitted no decision";

    let trace_writer_factory: orchestrator_runtime::spawner::TraceWriterFactory =
        std::sync::Arc::new(|conn| {
            Box::new(orchestrator_runtime::lifecycle_redis::RedisTraceWriter::new(conn))
                as Box<dyn orchestrator_types::TraceWriter + Send>
        });
    let outcome = surface_recon_block(
        &brief_id,
        role_name,
        &agent_id,
        container_name,
        reason,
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

    // Assert 1: terminal ReworkNeeded with one Blocker.
    match outcome.verdict.kind {
        VerdictKind::ReworkNeeded { findings } => {
            assert_eq!(findings.len(), 1, "exactly one Blocker finding expected");
            assert_eq!(findings[0].severity, Severity::Blocker);
            assert_eq!(findings[0].message, reason);
        }
        other => panic!("surface_recon_block must verdict ReworkNeeded; got {other:?}"),
    }

    // Assert 2: trace has a projector-translatable spawned Event.
    let has_spawned = trace_events.iter().any(|e| {
        if let orchestrator_types::EventKind::Event { payload } = &e.kind {
            payload
                .get("agent_event")
                .and_then(serde_json::Value::as_str)
                == Some("spawned")
                && payload.get("role_name").is_some()
        } else {
            false
        }
    });
    assert!(
        has_spawned,
        "block must emit a translatable CoderStarted (spawned Event with role_name)"
    );

    // Assert 3: trace has EventKind::Done (translate_done → RoleDone).
    let has_done = trace_events
        .iter()
        .any(|e| matches!(e.kind, orchestrator_types::EventKind::Done { .. }));
    assert!(
        has_done,
        "block must emit a translatable RoleDone (EventKind::Done)"
    );
}
