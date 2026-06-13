//! Regression fence: the failure-motive key outlives the trace stream.
//!
//! Drives a brief through a failing reviewer round, trims its trace stream to
//! zero (simulating the terminal cleanup that deletes the trace), then asserts
//! the `:motive` key is present and carries that round's Blocker findings.
//!
//! Live-Redis, gated on `AGENTRY_TEST_REDIS_URL` (default
//! `redis://127.0.0.1:6380`). Stay `#[ignore]` so the workspace-wide `cargo
//! test` pass stays green without a Redis dependency.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test misc_domain -- failure_motive_durability --ignored`

use orchestrator_infra::redis_io;
use orchestrator_infra::RedisConfig;
use orchestrator_types::{BriefId, FindingOrigin, ReviewFinding, Severity};
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn slug() -> String {
    format!(
        "brf_test_motive_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

async fn purge(conn: &mut redis::aio::ConnectionManager, brief_id: &BriefId) {
    for suffix in ["trace", "motive", "body"] {
        let _: redis::RedisResult<()> = conn
            .del(format!("agentry:brief:{}:{suffix}", brief_id.0))
            .await;
    }
}

/// Write a dummy XADD entry to the brief's trace so the key materialises, then
/// XTRIM it to 0 to simulate the terminal cleanup that deletes the stream.
async fn seed_and_trim_trace(conn: &mut redis::aio::ConnectionManager, brief_id: &BriefId) {
    let trace_key = brief_id.key_trace();
    let _: redis::RedisResult<String> = redis::cmd("XADD")
        .arg(&trace_key)
        .arg("*")
        .arg("event")
        .arg("{\"kind\":{\"Event\":{\"payload\":{\"test\":true}}}}")
        .query_async(conn)
        .await;
    // Trim to 0 — same XTRIM the terminal cleanup issues.
    let _: redis::RedisResult<i64> = redis::cmd("XTRIM")
        .arg(&trace_key)
        .arg("MAXLEN")
        .arg(0)
        .query_async(conn)
        .await;
}

async fn trace_len(conn: &mut redis::aio::ConnectionManager, brief_id: &BriefId) -> i64 {
    let trace_key = brief_id.key_trace();
    redis::cmd("XLEN")
        .arg(&trace_key)
        .query_async(conn)
        .await
        .unwrap_or(0)
}

/// The core regression: after `upsert_failure_motive` the motive key is
/// present and carries the round's Blocker findings, even after the trace
/// stream is trimmed to zero.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn motive_key_present_after_trace_trimmed() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");

    let brief_id = BriefId(slug());
    purge(&mut conn, &brief_id).await;

    // Seed and immediately trim the trace — simulating a reviewer round
    // followed by terminal cleanup.
    seed_and_trim_trace(&mut conn, &brief_id).await;
    assert_eq!(
        trace_len(&mut conn, &brief_id).await,
        0,
        "pre-condition: trace trimmed to zero"
    );

    // Build a Blocker finding that matches what a reviewer-mechanical round
    // would emit — file, line, rule, category, and message all present.
    let blocker = ReviewFinding {
        file: Some("crates/orchestrator-runtime/src/outcome_processing.rs".into()),
        line: Some(42),
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "cargo".into(),
            rule: Some("E0308".into()),
        },
        category: "type_mismatch".into(),
        message: "expected `u32`, found `&str`".into(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    };
    // A Warn-severity finding — must NOT appear in the motive (filtered out).
    let warn = ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Model {
            reviewer_agent_id: "reviewer-claude-agentry".into(),
        },
        category: "style".into(),
        message: "consider renaming this variable".into(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    };

    let at: orchestrator_types::Ts = chrono::DateTime::parse_from_rfc3339("2026-06-13T00:00:00Z")
        .expect("parse ts")
        .with_timezone(&chrono::Utc);
    redis_io::upsert_failure_motive(
        &mut conn,
        &brief_id,
        &[blocker.clone(), warn],
        Some("cause:infra_acceptance"),
        at,
    )
    .await
    .expect("upsert_failure_motive");

    // Motive key must be present even though the trace is gone.
    let motive_key = brief_id.key_motive();
    let raw: Option<String> = conn.get(&motive_key).await.expect("GET motive");
    let raw = raw.expect("motive key must be present after upsert");

    let payload: serde_json::Value = serde_json::from_str(&raw).expect("parse motive JSON");

    let findings = payload["findings"].as_array().expect("findings array");
    assert_eq!(
        findings.len(),
        1,
        "only the Blocker must be persisted, not the Warn; got: {findings:?}"
    );
    let f = &findings[0];
    assert_eq!(
        f["file"].as_str(),
        Some("crates/orchestrator-runtime/src/outcome_processing.rs"),
        "file field"
    );
    assert_eq!(f["line"].as_u64(), Some(42), "line field");
    assert_eq!(
        f["category"].as_str(),
        Some("type_mismatch"),
        "category field"
    );
    assert_eq!(
        f["message"].as_str(),
        Some("expected `u32`, found `&str`"),
        "message field"
    );
    let origin_kind = f["origin"]["kind"].as_str().expect("origin.kind");
    assert_eq!(origin_kind, "mechanical", "origin.kind field");
    let rule = f["origin"]["rule"].as_str().expect("origin.rule");
    assert_eq!(rule, "E0308", "origin.rule field");

    assert_eq!(
        payload["cause"].as_str(),
        Some("cause:infra_acceptance"),
        "cause field"
    );

    // TTL must be set (30 days).
    let ttl: i64 = redis::cmd("TTL")
        .arg(&motive_key)
        .query_async(&mut conn)
        .await
        .expect("TTL");
    assert!(
        ttl > 0,
        "motive key must have a positive TTL (30-day expiry); got: {ttl}"
    );
    let thirty_days: i64 = 30 * 24 * 60 * 60;
    assert!(
        ttl <= thirty_days,
        "motive TTL must not exceed 30 days; got: {ttl}"
    );

    purge(&mut conn, &brief_id).await;
}

/// Second upsert wins: a later rework round's findings replace an earlier
/// round's. The motive key always holds the most recent data.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn later_round_overwrites_earlier_motive() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");

    let brief_id = BriefId(format!("{}_overwrite", slug()));
    purge(&mut conn, &brief_id).await;

    let make_blocker = |msg: &str| ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Model {
            reviewer_agent_id: "reviewer-claude-agentry".into(),
        },
        category: "logic".into(),
        message: msg.into(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    };

    let at = orchestrator_types::Ts::from(
        chrono::DateTime::parse_from_rfc3339("2026-06-13T01:00:00Z")
            .expect("parse ts1")
            .with_timezone(&chrono::Utc),
    );
    redis_io::upsert_failure_motive(
        &mut conn,
        &brief_id,
        &[make_blocker("round 1 blocker")],
        Some("cause:rework"),
        at,
    )
    .await
    .expect("upsert round 1");

    let at2 = orchestrator_types::Ts::from(
        chrono::DateTime::parse_from_rfc3339("2026-06-13T02:00:00Z")
            .expect("parse ts2")
            .with_timezone(&chrono::Utc),
    );
    redis_io::upsert_failure_motive(
        &mut conn,
        &brief_id,
        &[make_blocker("round 2 blocker")],
        Some("cause:rework"),
        at2,
    )
    .await
    .expect("upsert round 2");

    let raw: Option<String> = conn.get(brief_id.key_motive()).await.expect("GET motive");
    let raw = raw.expect("motive key present");
    let payload: serde_json::Value = serde_json::from_str(&raw).expect("parse");
    let findings = payload["findings"].as_array().expect("findings array");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0]["message"].as_str(),
        Some("round 2 blocker"),
        "second upsert must overwrite the first"
    );

    purge(&mut conn, &brief_id).await;
}
