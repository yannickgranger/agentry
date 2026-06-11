//! Pins the fix from #1084: `pr_landed_externally` must return `false` when
//! the brief's state_log contains no `PrTracking` event, even when the old
//! forge `head=` query path would have lied (any merged PR on the repo would
//! have returned `true`).

use orchestrator_dashboard::routes::views::pr_landed_externally;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason, RetryBudget};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{BriefId, EventVerdict};
use redis::AsyncCommands;
use std::collections::BTreeMap;

fn redis_url_or_skip() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn fresh_id(tag: &str) -> String {
    format!(
        "brf_test_{tag}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

async fn seed_state_log_entry(
    conn: &mut redis::aio::ConnectionManager,
    state_log_key: &str,
    record: &BriefStateRecord,
) {
    let json = serde_json::to_string(record).expect("serialize record");
    let _: String = conn
        .xadd(state_log_key, "*", &[("record", json.as_str())])
        .await
        .expect("xadd state_log entry");
}

/// A Failed brief whose state_log contains only Submitted → Walking(None) →
/// Failed entries (no PrTracking event) must return `false` from
/// `pr_landed_externally`, never reach the forge.
#[tokio::test(flavor = "current_thread")]
async fn no_pr_tracking_event_returns_false() {
    let Some(url) = redis_url_or_skip() else {
        eprintln!("AGENTRY_TEST_REDIS_URL not set — skipping pr_landed_externally test");
        return;
    };

    let brief_id = fresh_id("prl_no_tracking");
    let client = redis::Client::open(url.as_str()).expect("redis client");
    let mut conn = redis::aio::ConnectionManager::new(client)
        .await
        .expect("redis conn");
    let state_log_key = format!("agentry:brief:{brief_id}:state_log");

    seed_state_log_entry(
        &mut conn,
        &state_log_key,
        &BriefStateRecord {
            brief_id: BriefId(brief_id.clone()),
            state: BriefState::Submitted,
            parent_brief_id: None,
            composition_role: None,
            at: chrono::Utc::now(),
        },
    )
    .await;

    seed_state_log_entry(
        &mut conn,
        &state_log_key,
        &BriefStateRecord {
            brief_id: BriefId(brief_id.clone()),
            state: BriefState::Walking {
                node_id: NodeId("coder-claude-agentry".to_string()),
                evidence: BTreeMap::<NodeId, EventVerdict>::new(),
                run_data: RunData::None,
                retry: RetryBudget { attempt: 1, max: 3 },
                prior_round_findings: vec![],
                waived_findings: vec![],
            },
            parent_brief_id: None,
            composition_role: None,
            at: chrono::Utc::now(),
        },
    )
    .await;

    seed_state_log_entry(
        &mut conn,
        &state_log_key,
        &BriefStateRecord {
            brief_id: BriefId(brief_id.clone()),
            state: BriefState::Failed {
                reason: Reason::AcceptanceFailed {
                    detail: "test run: no pr tracking".into(),
                },
            },
            parent_brief_id: None,
            composition_role: None,
            at: chrono::Utc::now(),
        },
    )
    .await;

    let http_client = reqwest::Client::new();
    // forge_host is deliberately an invalid domain — the function must
    // return false before any HTTP attempt (no PrTracking in state_log).
    let result = pr_landed_externally(
        &brief_id,
        "yg/test-repo",
        "gitea.example.invalid",
        "",
        &http_client,
        &mut conn,
    )
    .await;

    let _: () = conn.del(&state_log_key).await.unwrap_or(());

    assert!(
        !result,
        "pr_landed_externally must return false when state_log has no PrTracking event"
    );
}
