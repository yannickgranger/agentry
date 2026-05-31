//! Trace-stream contract test for the `push_decide_event` decision helper.
//!
//! NOTE (#1388): the daemon NO LONGER auto-synthesizes a `CaptainAccepted`
//! for autonomous briefs on `cause:self_review_disagreed` — accept-all v0 was
//! removed (#1309). A disagreement now PARKS the brief at
//! `Walking{OperatorDecision}`; the operator decides via `captain decide`
//! (and the future embedded Commandant, #612, will escalate to the
//! officer-in-charge). `push_decide_event` with `AUTONOMOUS_AGENT_ID` remains
//! the helper behind that future Commandant escalation path — distinct from
//! `captain-cli` so audit / dashboards can tell auto-decisions from manual
//! ones. This test pins that helper's trace-stream contract: it writes
//! exactly one `CaptainAccepted` tagged with the autonomous agent id.
//!
//! Live-Redis: gated on `AGENTRY_TEST_REDIS_URL` (default
//! `redis://127.0.0.1:6380`) and `#[ignore]`d so the workspace-wide
//! `cargo test` pass stays green without a Redis dependency. The
//! daemon-side branch in `handle_brief()` is intentionally small; a
//! higher-fidelity live test can land separately if needed.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test autonomous_resolver_test -- --ignored`

use orchestrator_runtime::cli_decide::{push_decide_event, AUTONOMOUS_AGENT_ID, DECIDE_AGENT_ID};
use orchestrator_types::lifecycle::BriefEvent;
use orchestrator_types::{Event, EventKind};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

async fn cleanup(conn: &mut ConnectionManager, brief_id: &str) {
    let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{brief_id}:trace")).await;
}

async fn read_trace_brief_events(
    conn: &mut ConnectionManager,
    brief_id: &str,
) -> Vec<(String, BriefEvent)> {
    use redis::streams::StreamRangeReply;
    let key = format!("agentry:brief:{brief_id}:trace");
    let reply: redis::RedisResult<StreamRangeReply> = redis::cmd("XRANGE")
        .arg(&key)
        .arg("-")
        .arg("+")
        .query_async(conn)
        .await;
    let reply = match reply {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for entry in reply.ids {
        let agent = match entry.map.get("agent") {
            Some(redis::Value::BulkString(b)) => {
                std::str::from_utf8(b).expect("utf8 agent").to_string()
            }
            Some(redis::Value::SimpleString(s)) => s.clone(),
            _ => continue,
        };
        let body = match entry.map.get("event") {
            Some(redis::Value::BulkString(b)) => {
                std::str::from_utf8(b).expect("utf8 event").to_string()
            }
            Some(redis::Value::SimpleString(s)) => s.clone(),
            _ => continue,
        };
        let event: Event = serde_json::from_str(&body).expect("parse Event");
        if let EventKind::Event { payload } = event.kind {
            if let Ok(brief_event) = serde_json::from_value::<BriefEvent>(payload) {
                out.push((agent, brief_event));
            }
        }
    }
    out
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn push_decide_event_writes_captain_accepted_from_autonomous_agent() {
    // Directly call push_decide_event with AUTONOMOUS_AGENT_ID and a
    // CaptainAccepted event, then assert that the trace stream contains
    // exactly one such record with agent = "autonomous-policy". Post-#1388
    // the daemon no longer auto-calls this on disagreement (the brief parks);
    // this pins the helper's contract for the future embedded-Commandant
    // escalation path. The daemon-side gate on
    // EscalationMode::Autonomous is a single equality check; a
    // higher-fidelity live test driving the full daemon path can land
    // in a follow-up.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let brief_id = "test_autonomous_resolver_001";
    cleanup(&mut conn, brief_id).await;

    let result = async {
        push_decide_event(
            &mut conn,
            brief_id,
            &BriefEvent::CaptainAccepted,
            AUTONOMOUS_AGENT_ID,
        )
        .await
        .expect("push_decide_event must succeed");

        let entries = read_trace_brief_events(&mut conn, brief_id).await;
        let auto_accepts: Vec<&(String, BriefEvent)> = entries
            .iter()
            .filter(|(agent, ev)| {
                agent == AUTONOMOUS_AGENT_ID && matches!(ev, BriefEvent::CaptainAccepted)
            })
            .collect();
        assert_eq!(
            auto_accepts.len(),
            1,
            "trace stream must carry exactly one CaptainAccepted from \
             {AUTONOMOUS_AGENT_ID}, got entries={entries:?}",
        );

        // Provenance: AUTONOMOUS_AGENT_ID must be distinct from
        // DECIDE_AGENT_ID so dashboards / audit can tell auto-decisions
        // apart from operator-pushed captain-cli decisions.
        assert_ne!(
            AUTONOMOUS_AGENT_ID, DECIDE_AGENT_ID,
            "autonomous-policy and captain-cli must remain distinct actors",
        );
        Ok::<(), String>(())
    }
    .await;

    cleanup(&mut conn, brief_id).await;
    result.expect("test body");
}
