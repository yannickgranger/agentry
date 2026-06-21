//! Integration tests for the boot-time orphan scan (#471a + #471b).
//!
//! Live-Redis like the rest of this crate's redis-integration suite:
//! gate on `AGENTRY_TEST_REDIS_URL` (default `redis://127.0.0.1:6380`)
//! and stay `#[ignore]` so the workspace-wide `cargo test` pass stays
//! green without a Redis dependency.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test daemon_resume -- --ignored`

use crate::probe_executor::ProbeExecutor;
use async_trait::async_trait;
use orchestrator_runtime::daemon_resume::{resume_orphans, ResumeReport};
use orchestrator_runtime::executor::Executor;
use orchestrator_runtime::lifecycle_ports::{
    EventSource, EventSourceError, StateProjector, StateProjectorError,
};
use orchestrator_types::lifecycle::{BriefEvent, BriefState, BriefStateRecord, Reason};
use orchestrator_types::{now, Brief, BriefId, Budget, EscalationMode, VersionedRef};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// No-op `Executor` for resume tests, typed as the trait object `resume_orphans`
/// expects. The resumed `projector_task`'s sink holds one for terminal
/// teardown, but these tests never reattach a real run, so `list_runs` stays
/// empty and no signal fires.
fn noop_executor() -> Arc<dyn Executor + Send + Sync> {
    Arc::new(ProbeExecutor::all_alive())
}

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

async fn cleanup(conn: &mut ConnectionManager, brief_ids: &[&str]) {
    for id in brief_ids {
        let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{id}:state")).await;
        let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{id}:state_log")).await;
        let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{id}:body")).await;
        let _: redis::RedisResult<()> = conn
            .del(format!("agentry:brief:{id}:state_projector_cursor"))
            .await;
        let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{id}:trace")).await;
    }
}

async fn seed_state(conn: &mut ConnectionManager, brief_id: &str, state: BriefState) {
    let record = BriefStateRecord {
        brief_id: BriefId(brief_id.into()),
        state,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let json = serde_json::to_string(&record).expect("serialize seed");
    let key = format!("agentry:brief:{brief_id}:state");
    let _: () = conn.set(&key, json.as_str()).await.expect("seed SET");
}

async fn seed_body(conn: &mut ConnectionManager, brief_id: &str, topology: &VersionedRef) {
    let brief = Brief {
        id: BriefId(brief_id.into()),
        project: None,
        topology: topology.clone(),
        payload: serde_json::json!({}),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::default(),
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "test".into(),
        submitted_at: now(),
    };
    let json = serde_json::to_string(&brief).expect("serialize brief");
    let key = format!("agentry:brief:{brief_id}:body");
    let _: () = conn.set(&key, json.as_str()).await.expect("seed body");
}

async fn read_state(conn: &mut ConnectionManager, brief_id: &str) -> BriefStateRecord {
    let key = format!("agentry:brief:{brief_id}:state");
    let raw: Option<String> = conn.get(&key).await.expect("read state");
    let raw = raw.expect("state present");
    serde_json::from_str(&raw).expect("parse state")
}

async fn read_log_records(conn: &mut ConnectionManager, brief_id: &str) -> Vec<BriefStateRecord> {
    use redis::streams::StreamRangeReply;
    let key = format!("agentry:brief:{brief_id}:state_log");
    let reply: StreamRangeReply = redis::cmd("XRANGE")
        .arg(&key)
        .arg("-")
        .arg("+")
        .query_async(conn)
        .await
        .expect("xrange");
    let mut out = Vec::new();
    for entry in reply.ids {
        if let Some(redis::Value::BulkString(bytes)) = entry.map.get("record") {
            let s = std::str::from_utf8(bytes).expect("utf8");
            out.push(serde_json::from_str(s).expect("parse log record"));
        }
    }
    out
}

/// Test-only `EventSource` that immediately returns `Ok(None)`. The
/// projector_task breaks its loop on `None`, so the spawned task exits
/// cleanly without touching the trace stream — which is precisely what
/// we want here: the contract under test is "reattach calls the
/// factories and spawns the task," not "the task drives the FSM end to
/// end."
struct NoopEventSource;

#[async_trait]
impl EventSource for NoopEventSource {
    async fn next(&mut self) -> Result<Option<BriefEvent>, EventSourceError> {
        Ok(None)
    }
}

/// Test-only `StateProjector` that succeeds without touching Redis.
struct NoopStateProjector;

#[async_trait]
impl StateProjector for NoopStateProjector {
    async fn write(
        &mut self,
        _record: &BriefStateRecord,
        _last_trace_id: &str,
    ) -> Result<(), StateProjectorError> {
        Ok(())
    }
}

type EventFactory = Arc<dyn Fn(BriefId, String) -> Box<dyn EventSource + Send> + Send + Sync>;
type ProjectorFactory = Arc<dyn Fn(BriefId) -> Box<dyn StateProjector + Send> + Send + Sync>;

/// Counter-bearing factory pair. The returned `Arc`s are the shape the
/// production caller (`orchestratord`) wires; the captured counters let
/// the test assert the factories were invoked the expected number of
/// times.
fn noop_factories() -> (
    EventFactory,
    ProjectorFactory,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
) {
    let event_calls = Arc::new(AtomicUsize::new(0));
    let projector_calls = Arc::new(AtomicUsize::new(0));
    let event_calls_factory = Arc::clone(&event_calls);
    let projector_calls_factory = Arc::clone(&projector_calls);
    let event_factory: EventFactory = Arc::new(move |_brief_id, _entry_node| {
        event_calls_factory.fetch_add(1, Ordering::SeqCst);
        Box::new(NoopEventSource)
    });
    let projector_factory: ProjectorFactory = Arc::new(move |_brief_id| {
        projector_calls_factory.fetch_add(1, Ordering::SeqCst);
        Box::new(NoopStateProjector)
    });
    (
        event_factory,
        projector_factory,
        event_calls,
        projector_calls,
    )
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn resume_skips_terminal_records() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let failed_id = "test_brief_terminal_failed_001";
    let shipped_id = "test_brief_terminal_shipped_001";
    cleanup(&mut conn, &[failed_id, shipped_id]).await;

    let result = async {
        seed_state(
            &mut conn,
            failed_id,
            BriefState::Failed {
                reason: Reason::BudgetExhausted,
            },
        )
        .await;
        seed_state(&mut conn, shipped_id, BriefState::Shipped).await;

        let before_failed = read_state(&mut conn, failed_id).await;
        let before_shipped = read_state(&mut conn, shipped_id).await;

        let (event_factory, projector_factory, _, _) = noop_factories();
        let report = resume_orphans(
            &mut conn,
            &event_factory,
            &projector_factory,
            None,
            &noop_executor(),
        )
        .await
        .expect("resume");
        assert_eq!(
            report,
            ResumeReport {
                scanned: 0,
                failed_dead: 0,
                kept_alive: 0,
                reattach_failed: 0,
                stranded_failed: 0,
            },
            "terminal records must be filtered before counting",
        );

        let after_failed = read_state(&mut conn, failed_id).await;
        let after_shipped = read_state(&mut conn, shipped_id).await;
        assert_eq!(
            before_failed, after_failed,
            "Failed seed must not be rewritten",
        );
        assert_eq!(
            before_shipped, after_shipped,
            "Shipped seed must not be rewritten",
        );

        let failed_log = read_log_records(&mut conn, failed_id).await;
        let shipped_log = read_log_records(&mut conn, shipped_id).await;
        assert!(
            failed_log.is_empty(),
            "no state_log entry must be appended for terminal Failed seed, got {failed_log:?}",
        );
        assert!(
            shipped_log.is_empty(),
            "no state_log entry must be appended for terminal Shipped seed, got {shipped_log:?}",
        );

        Ok::<(), String>(())
    }
    .await;

    cleanup(&mut conn, &[failed_id, shipped_id]).await;
    result.expect("test body");
}

/// WIRE-COMPAT 1: A freshly-booted daemon with no `:state` records at
/// all returns the empty report cleanly.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn resume_empty_redis_returns_empty_report() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;

    // No seed. We can't guarantee the live Redis is empty of other
    // briefs, so this only pins the no-error contract — the report
    // counts may be non-zero from neighbouring data, but the call must
    // succeed and return the `ResumeReport` shape.
    let (event_factory, projector_factory, _, _) = noop_factories();
    let report = resume_orphans(
        &mut conn,
        &event_factory,
        &projector_factory,
        None,
        &noop_executor(),
    )
    .await
    .expect("resume must not error on empty");
    assert!(
        report.scanned
            == report.failed_dead + report.kept_alive + report.reattach_failed,
        "scanned must equal failed_dead + kept_alive + reattach_failed for the records this run touched",
    );
}

/// #1965: a brief with a `:body` AND a `:walker_claim` but NO `:state`
/// was consumed from the intake stream and lost when the daemon died
/// before its state was minted — the persisted cursor is past its
/// entry, so no future intake will admit it. The resume scan's second
/// pass must fail it LOUDLY (terminal `Failed`), while a body WITHOUT
/// a claim (queued ahead of the cursor, or pre-claim residue) must be
/// left untouched.
#[tokio::test]
#[ignore]
async fn resume_fails_stranded_claim_and_leaves_unclaimed_body() {
    let Some(url) = test_redis_url() else {
        eprintln!("AGENTRY_TEST_REDIS_URL absent; skipping");
        return;
    };
    let mut conn = open_conn(&url).await;

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let stranded_id = format!("test_stranded_claim_{}_{}", std::process::id(), nanos);
    let queued_id = format!("test_queued_body_{}_{}", std::process::id(), nanos);
    let topology = VersionedRef {
        name: "noop-team".into(),
        version: 1,
    };

    // Stranded: body + walker_claim, no state.
    seed_body(&mut conn, &stranded_id, &topology).await;
    let claim_key = format!("agentry:brief:{stranded_id}:walker_claim");
    let _: () = conn
        .set(&claim_key, "holder-test")
        .await
        .expect("seed claim");
    // Queued: body only.
    seed_body(&mut conn, &queued_id, &topology).await;

    let (event_factory, projector_factory, _ec, _pc) = noop_factories();
    let report = resume_orphans(
        &mut conn,
        &event_factory,
        &projector_factory,
        None,
        &noop_executor(),
    )
    .await
    .expect("resume scan");

    let stranded_state_key = format!("agentry:brief:{stranded_id}:state");
    let stranded_state: Option<String> = conn
        .get(&stranded_state_key)
        .await
        .expect("read stranded state");
    let queued_state_key = format!("agentry:brief:{queued_id}:state");
    let queued_state: Option<String> = conn.get(&queued_state_key).await.expect("read queued");

    // Cleanup BEFORE asserting (shared redis hygiene).
    cleanup(&mut conn, &[&stranded_id, &queued_id]).await;
    let _: redis::RedisResult<()> = conn.del(&claim_key).await;

    // >= because a shared instance may carry other genuine strands the
    // pass also (correctly) failed.
    assert!(
        report.stranded_failed >= 1,
        "stranded claim must be counted in stranded_failed (#1965), got {report:?}"
    );
    let stranded_state = stranded_state.expect("stranded brief must have a :state minted (#1965)");
    let record: BriefStateRecord =
        serde_json::from_str(&stranded_state).expect("parse stranded state");
    assert!(
        matches!(
            record.state,
            BriefState::Failed {
                reason: Reason::DaemonRestartedDuringExecution
            }
        ),
        "stranded claim must land terminal Failed {{ DaemonRestartedDuringExecution }}, got {:?}",
        record.state
    );
    assert!(
        queued_state.is_none(),
        "a body WITHOUT a walker_claim must NOT be failed by the stranded pass (#1965)"
    );
}
