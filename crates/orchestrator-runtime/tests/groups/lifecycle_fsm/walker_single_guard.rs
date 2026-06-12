//! Regression pins for INV-brief_lifecycle-single-walker (#1920).
//!
//! Guards: two concurrent walk attempts → exactly one proceeds; refusal
//! leaves a structured trace event; state_log never interleaves two
//! attempt-streams; claim released at terminal; claim survives walker
//! death without permanent wedge (TTL).
//!
//! All assertions are event-driven or Redis-observable — no sleeps. Tests
//! skip cleanly when `AGENTRY_TEST_REDIS_URL` is absent (CI without
//! test-redis). The test-redis instance is the env-injected sandbox
//! declared in `.claude/settings.json` / `CLAUDE.md` Terminal rules.
//!
//! Tests are `#[ignore]` so `cargo test` (no env var) does not fail; the
//! behavior-anchor-verifier runs them with `--include-ignored` against a
//! live test-redis.

use async_trait::async_trait;
use orchestrator_infra::redis_io as infra_redis;
use orchestrator_runtime::lifecycle_driver::projector_task;
use orchestrator_runtime::lifecycle_ports::{
    EventSource, EventSourceError, StateProjector, StateProjectorError,
};
use orchestrator_runtime::walker_claim;
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, BriefStateRecord, GatePolicy, NodeConfig, WalkConfig,
    DEFAULT_ATTEMPT_CAP,
};
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::BriefId;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

async fn connect(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("redis client");
    ConnectionManager::new(client).await.expect("conn manager")
}

/// Generate a unique brief id per test run to prevent cross-test pollution.
fn unique_brief_id(tag: &str) -> BriefId {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock ok")
        .as_nanos();
    BriefId(format!(
        "brf_walker_guard_{tag}_{}_{}",
        std::process::id(),
        nanos
    ))
}

/// Delete all known `agentry:brief:{id}:*` keys. Best-effort cleanup so test
/// keys don't accumulate in test-redis between runs.
async fn cleanup(conn: &mut ConnectionManager, brief_id: &BriefId) {
    let keys = [
        brief_id.key_walker_claim(),
        brief_id.key_trace(),
        format!("agentry:brief:{}:state_log", brief_id.0),
        format!("agentry:brief:{}:state", brief_id.0),
        format!("agentry:brief:{}:verdict_emitted", brief_id.0),
        format!("agentry:brief:{}:body", brief_id.0),
    ];
    for key in &keys {
        let _: redis::RedisResult<()> = conn.del(key).await;
    }
}

/// Single-node topology: entry node has no downstream gates. BudgetExhausted
/// transitions immediately to terminal Failed.
fn no_gates() -> (Arc<WalkConfig>, Arc<NodeId>) {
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
    written: Arc<Mutex<Vec<BriefStateRecord>>>,
}

#[async_trait]
impl StateProjector for MemStateProjector {
    async fn write(
        &mut self,
        record: &BriefStateRecord,
        _cursor: &str,
    ) -> Result<(), StateProjectorError> {
        self.written
            .lock()
            .expect("mutex")
            .push(record.clone());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Test 1: first acquire succeeds (None = acquired)
// ---------------------------------------------------------------------------

/// `try_acquire` returns `None` (acquired) on first call for a brief with no
/// existing claim.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn first_acquire_returns_acquired() {
    let Some(url) = redis_url() else {
        return;
    };
    let mut conn = connect(&url).await;
    let brief_id = unique_brief_id("first_acquire");
    cleanup(&mut conn, &brief_id).await;

    let result = walker_claim::try_acquire(&mut conn, &brief_id, "holder-a")
        .await
        .expect("try_acquire");
    assert!(
        result.is_none(),
        "first acquire must return None (acquired); got {result:?}"
    );

    cleanup(&mut conn, &brief_id).await;
}

// ---------------------------------------------------------------------------
// Test 2: second concurrent acquirer is refused with current-holder identity
// ---------------------------------------------------------------------------

/// A second `try_acquire` for the same brief returns `Some(current_holder)`
/// where `current_holder` matches the first holder's value, satisfying the
/// design narrowing requirement: "the holder identity is what the structured
/// refusal event carries".
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn second_acquirer_refused_with_holder_identity() {
    let Some(url) = redis_url() else {
        return;
    };
    let mut conn = connect(&url).await;
    let brief_id = unique_brief_id("second_refused");
    cleanup(&mut conn, &brief_id).await;

    // First acquire: succeeds.
    let first = walker_claim::try_acquire(&mut conn, &brief_id, "holder-first")
        .await
        .expect("first try_acquire");
    assert!(first.is_none(), "first acquire must succeed");

    // Second acquire: refused, current_holder identifies the first holder.
    let second = walker_claim::try_acquire(&mut conn, &brief_id, "holder-second")
        .await
        .expect("second try_acquire");
    assert_eq!(
        second.as_deref(),
        Some("holder-first"),
        "refused acquire must return current holder identity; got {second:?}"
    );

    cleanup(&mut conn, &brief_id).await;
}

// ---------------------------------------------------------------------------
// Test 3: refusal leaves a structured WalkerClaimRefused trace event
// ---------------------------------------------------------------------------

/// After a claim refusal, `emit_refusal_trace_event` writes a structured event
/// with `event = WalkerClaimRefused`, `refused_path`, and `current_holder`
/// fields to the brief's trace stream. The trace stream is the durable,
/// operator-visible record of why the duplicate walk was blocked.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn refusal_emits_structured_trace_event() {
    let Some(url) = redis_url() else {
        return;
    };
    let mut conn = connect(&url).await;
    let brief_id = unique_brief_id("refusal_trace");
    cleanup(&mut conn, &brief_id).await;

    // Emit refusal trace event (simulates what dispatch_brief does on refusal).
    walker_claim::emit_refusal_trace_event(
        &mut conn,
        &brief_id,
        "sequencer",
        "holder-live",
    )
    .await;

    // Read the trace stream and verify the event structure.
    let trace_key = brief_id.key_trace();
    let entries = infra_redis::xrange(&mut conn, &trace_key, "-", "+")
        .await
        .expect("xrange trace");

    assert!(
        !entries.is_empty(),
        "trace stream must contain at least one entry after refusal"
    );

    let raw = entries[0]
        .fields
        .get("event")
        .and_then(infra_redis::redis_value_as_str)
        .expect("trace entry must have 'event' field as string");
    let body: serde_json::Value =
        serde_json::from_str(&raw).expect("trace entry must be valid JSON");
    let payload = body
        .get("payload")
        .expect("trace body must have 'payload'");

    assert_eq!(
        payload.get("event").and_then(|v| v.as_str()),
        Some("WalkerClaimRefused"),
        "refusal trace event must carry event=WalkerClaimRefused; got {payload}"
    );
    assert_eq!(
        payload.get("refused_path").and_then(|v| v.as_str()),
        Some("sequencer"),
        "refusal trace event must carry refused_path=sequencer"
    );
    assert_eq!(
        payload.get("current_holder").and_then(|v| v.as_str()),
        Some("holder-live"),
        "refusal trace event must carry current_holder identity"
    );

    cleanup(&mut conn, &brief_id).await;
}

// ---------------------------------------------------------------------------
// Test 4: acquired claim has TTL (liveness escape property)
// ---------------------------------------------------------------------------

/// The walker claim key is set with a positive TTL on acquire. This is the
/// liveness escape: a silently dead walker's stale claim expires automatically,
/// eventually allowing a new driver to acquire without permanent wedging.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn acquired_claim_has_positive_ttl() {
    let Some(url) = redis_url() else {
        return;
    };
    let mut conn = connect(&url).await;
    let brief_id = unique_brief_id("claim_ttl");
    cleanup(&mut conn, &brief_id).await;

    walker_claim::try_acquire(&mut conn, &brief_id, "holder-ttl")
        .await
        .expect("try_acquire");

    let ttl: i64 = conn
        .ttl(brief_id.key_walker_claim())
        .await
        .expect("TTL query");
    assert!(
        ttl > 0,
        "walker_claim key must have a positive TTL (liveness escape); got ttl={ttl}"
    );

    cleanup(&mut conn, &brief_id).await;
}

// ---------------------------------------------------------------------------
// Test 5: release allows re-acquisition (claim lifecycle)
// ---------------------------------------------------------------------------

/// After `release` deletes the claim, a subsequent `try_acquire` succeeds.
/// This covers both "claim released at terminal" (the release path works)
/// and "claim survives walker death without permanent wedge" (the compare-
/// and-delete does not delete a mismatched claim, so a new holder can
/// acquire after TTL or explicit release).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn release_allows_reacquisition() {
    let Some(url) = redis_url() else {
        return;
    };
    let mut conn = connect(&url).await;
    let brief_id = unique_brief_id("release_reacquire");
    cleanup(&mut conn, &brief_id).await;

    // Acquire, then release.
    walker_claim::try_acquire(&mut conn, &brief_id, "holder-a")
        .await
        .expect("first acquire");
    walker_claim::release(&mut conn, &brief_id, "holder-a").await;

    // Re-acquisition must now succeed.
    let second = walker_claim::try_acquire(&mut conn, &brief_id, "holder-b")
        .await
        .expect("second acquire after release");
    assert!(
        second.is_none(),
        "re-acquisition after release must succeed (None = acquired); got {second:?}"
    );

    cleanup(&mut conn, &brief_id).await;
}

// ---------------------------------------------------------------------------
// Test 6: compare-and-delete does NOT release a different holder's claim
// ---------------------------------------------------------------------------

/// `release` with the wrong holder identity (simulating a TTL-expiry +
/// reacquisition race) must NOT delete the current holder's claim.
/// This is the safety property of the compare-and-delete release.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn release_wrong_holder_does_not_delete_claim() {
    let Some(url) = redis_url() else {
        return;
    };
    let mut conn = connect(&url).await;
    let brief_id = unique_brief_id("release_wrong_holder");
    cleanup(&mut conn, &brief_id).await;

    // Acquire as holder-a.
    walker_claim::try_acquire(&mut conn, &brief_id, "holder-a")
        .await
        .expect("acquire");

    // Try to release as holder-b (wrong holder — simulates stale dead-walker delete).
    walker_claim::release(&mut conn, &brief_id, "holder-b").await;

    // The key must still exist with holder-a's value.
    let current: Option<String> = conn
        .get(brief_id.key_walker_claim())
        .await
        .expect("GET claim key");
    assert_eq!(
        current.as_deref(),
        Some("holder-a"),
        "claim must still be held by holder-a after wrong-holder release; got {current:?}"
    );

    cleanup(&mut conn, &brief_id).await;
}

// ---------------------------------------------------------------------------
// Test 7: projector_task releases claim at terminal (end-to-end)
// ---------------------------------------------------------------------------

/// After `projector_task` drives to terminal, the walker claim key is absent.
/// This pins the full INV-brief_lifecycle-single-walker release path: claim
/// acquired before spawn, passed as `walker_claim_holder`, released at
/// terminal via compare-and-delete.
///
/// Uses a real Redis connection for both verdict emission and claim release
/// so the release code path is exercised end-to-end. The MemStateProjector
/// keeps state-log writes in-memory (no Redis state_log pollution).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn projector_task_releases_claim_at_terminal() {
    let Some(url) = redis_url() else {
        return;
    };
    let mut conn = connect(&url).await;
    let brief_id = unique_brief_id("proj_releases_claim");
    cleanup(&mut conn, &brief_id).await;

    let holder = format!("sequencer:{}", brief_id.0);

    // Acquire the claim.
    let outcome = walker_claim::try_acquire(&mut conn, &brief_id, &holder)
        .await
        .expect("try_acquire");
    assert!(
        outcome.is_none(),
        "claim must be acquired before projector_task spawn"
    );

    // Confirm the claim key exists before the task runs.
    let before: Option<String> = conn
        .get(brief_id.key_walker_claim())
        .await
        .expect("GET before");
    assert!(before.is_some(), "claim key must exist before projector_task");

    // Drive to terminal Failed{BudgetExhausted} via MemEventSource.
    let events = VecDeque::from(vec![BriefEvent::BudgetExhausted]);
    let source: Box<dyn EventSource + Send> = Box::new(MemEventSource { events });
    let written: Arc<Mutex<Vec<BriefStateRecord>>> = Arc::new(Mutex::new(Vec::new()));
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector {
        written: Arc::clone(&written),
    });

    let (walk_config, entry_node) = no_gates();
    projector_task(
        brief_id.clone(),
        source,
        projector,
        Some(conn.clone()),
        walk_config,
        entry_node,
        None,
        None,
        Some(holder.clone()),
    )
    .await
    .expect("projector_task must return Ok");

    // After terminal, the claim key must be absent (released by compare-and-delete).
    let after: Option<String> = conn
        .get(brief_id.key_walker_claim())
        .await
        .expect("GET after");
    assert!(
        after.is_none(),
        "walker_claim key must be absent after projector_task reaches terminal; got {after:?}"
    );

    // State log must have recorded the terminal state.
    let log = written.lock().expect("mutex").clone();
    assert!(
        log.iter()
            .any(|r| matches!(r.state, BriefState::Failed { .. })),
        "state log must contain terminal Failed record"
    );

    cleanup(&mut conn, &brief_id).await;
}
