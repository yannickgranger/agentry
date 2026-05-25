//! Regression test for the intent-indexer chain trigger emitted by the
//! daemon on terminal verdict (Slice C of #920).
//!
//! Pins that `emit_intent_indexer_chain_trigger` publishes exactly one
//! entry to `agentry:briefs` whose topology is `agentry-sleeptime-v0:1`
//! and whose payload carries the source brief's id + target_repo.
//!
//! Live-Redis: gate on `AGENTRY_TEST_REDIS_URL` (default
//! `redis://127.0.0.1:6380`). Marked `#[ignore]` so the workspace-wide
//! `cargo test` pass does not require Redis.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test intent_indexer_trigger_test -- --ignored`

use orchestrator_infra::redis_io::{connect, redis_value_as_str, STREAM_BRIEFS};
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::dispatch_on_landing::{
    emit_intent_indexer_chain_trigger, INTENT_INDEXER_TOPOLOGY,
};
use orchestrator_types::{now, Brief, BriefId, Budget, EscalationMode, VersionedRef};
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn synthetic_source_brief(brief_id: &str) -> Brief {
    let mut payload_obj = serde_json::Map::new();
    payload_obj.insert(
        "target_repo".into(),
        serde_json::Value::String("yg/agentry".into()),
    );
    Brief {
        id: BriefId(brief_id.into()),
        project: None,
        topology: VersionedRef::new("test-team", 1),
        payload: serde_json::Value::Object(payload_obj),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::default(),
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "intent_indexer_trigger_test".into(),
        submitted_at: now(),
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn emit_intent_indexer_chain_trigger_publishes_one_brief() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");

    let source_id = format!(
        "brf_test_iit_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    let brief = synthetic_source_brief(&source_id);

    let baseline: usize = conn.xlen(STREAM_BRIEFS).await.expect("XLEN baseline");

    emit_intent_indexer_chain_trigger(&mut conn, &brief)
        .await
        .expect("emit_intent_indexer_chain_trigger");

    let post_len: usize = conn.xlen(STREAM_BRIEFS).await.expect("XLEN post");
    assert_eq!(
        post_len,
        baseline + 1,
        "expected exactly one new entry in {STREAM_BRIEFS}"
    );

    // Read the newly-appended entry and parse the brief body.
    let rev: redis::streams::StreamRangeReply = conn
        .xrevrange_count(STREAM_BRIEFS, "+", "-", 1usize)
        .await
        .expect("XREVRANGE");

    let entry = rev.ids.into_iter().next().expect("at least one entry");
    let new_stream_id = entry.id.clone();

    let body = entry
        .map
        .get("brief")
        .and_then(redis_value_as_str)
        .expect("'brief' field in stream entry");

    let synth: serde_json::Value = serde_json::from_str(&body).expect("valid JSON brief body");

    assert_eq!(
        synth["topology"]["name"].as_str().unwrap_or(""),
        INTENT_INDEXER_TOPOLOGY,
        "topology.name must be {INTENT_INDEXER_TOPOLOGY}"
    );
    assert_eq!(
        synth["topology"]["version"].as_u64().unwrap_or(0),
        1,
        "topology.version must be 1"
    );
    assert_eq!(
        synth["payload"]["source_brief_id"].as_str().unwrap_or(""),
        source_id,
        "payload.source_brief_id must match the source brief's id"
    );
    assert_eq!(
        synth["payload"]["target_repo"].as_str().unwrap_or(""),
        "yg/agentry",
        "payload.target_repo must mirror the source brief's target_repo"
    );

    // Cleanup: delete the synthesized brief body key, stream entry, and
    // idempotency marker so repeated test runs start clean.
    let synth_id = synth["id"].as_str().unwrap_or("").to_string();
    if !synth_id.is_empty() {
        let body_key = format!("agentry:brief:{synth_id}:body");
        let _: redis::RedisResult<()> = conn.del(&body_key).await;
    }
    let emit_key = format!("agentry:iit:{}:emitted", source_id);
    let _: redis::RedisResult<()> = conn.del(&emit_key).await;
    let _: redis::RedisResult<usize> = redis::cmd("XDEL")
        .arg(STREAM_BRIEFS)
        .arg(&new_stream_id)
        .query_async(&mut conn)
        .await;
}

/// Regression for #1082: a source brief whose topology is itself
/// `INTENT_INDEXER_TOPOLOGY` (an indexer brief's own terminal verdict)
/// must NOT publish any entry — the self-recursion guard short-circuits
/// the reducer before any state is mutated, including the per-source-brief
/// idempotency sentinel. Without this guard the chain trigger recurses
/// indefinitely on its own descendants (observed live 2026-05-25, depth 4
/// before manual abort).
#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn emit_intent_indexer_chain_trigger_skips_indexer_topology_self_recursion() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");

    let source_id = format!(
        "brf_test_iit_selfguard_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    let mut payload_obj = serde_json::Map::new();
    payload_obj.insert(
        "target_repo".into(),
        serde_json::Value::String("yg/agentry".into()),
    );
    let brief = Brief {
        id: BriefId(source_id.clone()),
        project: None,
        // Source brief is itself on the indexer's own topology — the
        // shape that triggered the live cascade.
        topology: VersionedRef::new(INTENT_INDEXER_TOPOLOGY, 1),
        payload: serde_json::Value::Object(payload_obj),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::default(),
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "intent_indexer_trigger_test".into(),
        submitted_at: now(),
    };

    let baseline: usize = conn.xlen(STREAM_BRIEFS).await.expect("XLEN baseline");

    emit_intent_indexer_chain_trigger(&mut conn, &brief)
        .await
        .expect("guard short-circuit must return Ok(())");

    let post_len: usize = conn.xlen(STREAM_BRIEFS).await.expect("XLEN post");
    assert_eq!(
        post_len, baseline,
        "self-recursion guard must NOT add any entry to {STREAM_BRIEFS}"
    );

    // The guard runs BEFORE the idempotency sentinel — verify the sentinel
    // key was NOT consumed by the no-op path, so a later legitimate emission
    // for the same id would still proceed (matters for daemon-restart replay
    // scenarios where the same brief id could conceivably reappear under a
    // non-indexer topology).
    let emit_key = format!("agentry:iit:{}:emitted", source_id);
    let sentinel: Option<String> = conn.get(&emit_key).await.expect("GET sentinel");
    assert!(
        sentinel.is_none(),
        "self-recursion guard must NOT consume the source-brief idempotency sentinel"
    );
}

/// Verify that a source brief without `target_repo` in its payload
/// does NOT publish any entry and returns Ok(()).
#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn emit_intent_indexer_chain_trigger_skips_brief_without_target_repo() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");

    let source_id = format!(
        "brf_test_iit_notarget_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    let brief = Brief {
        id: BriefId(source_id),
        project: None,
        topology: VersionedRef::new("test-team", 1),
        payload: serde_json::json!({}),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::default(),
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "intent_indexer_trigger_test".into(),
        submitted_at: now(),
    };

    let baseline: usize = conn.xlen(STREAM_BRIEFS).await.expect("XLEN baseline");

    emit_intent_indexer_chain_trigger(&mut conn, &brief)
        .await
        .expect("emit_intent_indexer_chain_trigger no-target_repo");

    let post_len: usize = conn.xlen(STREAM_BRIEFS).await.expect("XLEN post");
    assert_eq!(
        post_len, baseline,
        "no new entry should be added for a brief without target_repo"
    );
}
