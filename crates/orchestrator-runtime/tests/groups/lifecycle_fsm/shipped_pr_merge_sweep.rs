//! Regression tests for the shipped-PR merge sweep (#1956 D2).
//!
//! Replays the brf_work_1943a / PR #1953 scar: a brief verdicted Shipped
//! while the ci-watcher leg was still pending CI, leaving an open green PR
//! that no component ever merged. The sweep must detect the terminal-Shipped
//! brief, observe all-green statuses, POST the merge, and record the
//! delivery event.
//!
//! Tests use `wiremock` for the forge HTTP layer and a live Redis connection
//! (skipped when `AGENTRY_TEST_REDIS_URL` is absent). The inner
//! `run_sweep_pass` function accepts an explicit `forge_api_base` so tests
//! can point at the wiremock HTTP server without needing HTTPS.

use orchestrator_runtime::fsm_merge_status::{
    brief_id_from_auto_branch, is_shipped_pr_merge_candidate, run_sweep_pass,
};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, RetryBudget};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{now, BriefId};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn maybe_conn() -> Option<ConnectionManager> {
    let url = std::env::var("AGENTRY_TEST_REDIS_URL").ok()?;
    let client = redis::Client::open(url).ok()?;
    ConnectionManager::new(client).await.ok()
}

// ── pure-function classification tests ────────────────────────────────────────

#[test]
fn auto_branch_yields_brief_id() {
    assert_eq!(
        brief_id_from_auto_branch("auto/brf_work_1943a_v1"),
        Some("brf_work_1943a_v1")
    );
}

#[test]
fn non_auto_branch_yields_none() {
    assert_eq!(brief_id_from_auto_branch("work/some-feature"), None);
    assert_eq!(brief_id_from_auto_branch("fix/bug"), None);
    assert_eq!(brief_id_from_auto_branch(""), None);
}

// ── pure candidate-predicate tests (no I/O) ───────────────────────────────────

#[test]
fn shipped_brief_on_auto_branch_is_candidate() {
    assert!(is_shipped_pr_merge_candidate(
        "auto/brf_work_1943a_v1",
        &BriefState::Shipped
    ));
}

#[test]
fn walking_brief_on_auto_branch_is_not_candidate() {
    let walking = BriefState::Walking {
        node_id: NodeId("ci-watcher-agentry".into()),
        evidence: Default::default(),
        run_data: RunData::None,
        retry: RetryBudget { attempt: 1, max: 3 },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };
    assert!(!is_shipped_pr_merge_candidate(
        "auto/brf_work_1943a_v1",
        &walking
    ));
}

#[test]
fn shipped_brief_on_non_auto_branch_is_not_candidate() {
    assert!(!is_shipped_pr_merge_candidate(
        "work/some-feature",
        &BriefState::Shipped
    ));
    assert!(!is_shipped_pr_merge_candidate(
        "fix/bug",
        &BriefState::Shipped
    ));
    assert!(!is_shipped_pr_merge_candidate("", &BriefState::Shipped));
}

// ── integration tests (require Redis + forge mock) ────────────────────────────

/// 1943a regression: a shipped brief with an open PR whose CI is now green
/// must be merged by the sweep.
#[tokio::test]
async fn shipped_brief_with_all_green_statuses_is_merged() {
    let Some(mut conn) = maybe_conn().await else {
        eprintln!(
            "skipping shipped_pr_merge_sweep tests: no Redis at \
             AGENTRY_TEST_REDIS_URL — set it to run these"
        );
        return;
    };

    let brief_id = "brf_1943a_sweep_regression_shipped";
    let head_sha = "aabbccddeeff00112233445566778899aabbccdd";
    let pr_number: u32 = 1953;

    // Write terminal-Shipped state to Redis.
    let state_record = BriefStateRecord {
        brief_id: BriefId(brief_id.to_string()),
        state: BriefState::Shipped,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let state_json = serde_json::to_string(&state_record).expect("serialize BriefStateRecord");
    let state_key = BriefId(brief_id.to_string()).key_state();
    let _: () = conn
        .set_ex(&state_key, &state_json, 120u64)
        .await
        .expect("write brief state to Redis");

    // Forge mock.
    let server = MockServer::start().await;

    let pr_list = json!([{
        "number": pr_number,
        "head": {
            "ref": format!("auto/{brief_id}"),
            "sha": head_sha,
        },
        "mergeable": true,
    }]);
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/yg/agentry/pulls"))
        .respond_with(ResponseTemplate::new(200).set_body_json(pr_list))
        .mount(&server)
        .await;

    let status_path = format!("/api/v1/repos/yg/agentry/commits/{head_sha}/status");
    Mock::given(method("GET"))
        .and(path(status_path))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"state": "success"})))
        .mount(&server)
        .await;

    let merge_path = format!("/api/v1/repos/yg/agentry/pulls/{pr_number}/merge");
    Mock::given(method("POST"))
        .and(path(merge_path))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    // Run one sweep pass.
    let client = reqwest::Client::new();
    run_sweep_pass(&server.uri(), "test-token", &client, &mut conn).await;

    // Assert merge POST was called.
    let requests = server.received_requests().await.unwrap_or_default();
    let merge_posts: Vec<_> = requests
        .iter()
        .filter(|r| r.method == wiremock::http::Method::POST && r.url.path().ends_with("/merge"))
        .collect();
    assert_eq!(
        merge_posts.len(),
        1,
        "expected exactly 1 merge POST to forge; got {}: {requests:#?}",
        merge_posts.len()
    );

    // Assert delivery event was recorded.
    let delivery_key = format!("agentry:delivery:{brief_id}");
    let merged_val: Option<String> = conn.hget(&delivery_key, "merged").await.unwrap_or(None);
    assert_eq!(
        merged_val.as_deref(),
        Some("true"),
        "delivery hash must record merged=true after sweep merges the PR"
    );

    // Cleanup.
    let attempts_key = format!("{delivery_key}:attempts");
    let _: () = conn
        .del(&[&state_key, &delivery_key, &attempts_key])
        .await
        .unwrap_or(());
}

/// Walking (non-terminal) brief must be skipped — the live ci-watcher leg
/// owns the merge for briefs still in progress.
#[tokio::test]
async fn walking_brief_pr_is_not_merged() {
    let Some(mut conn) = maybe_conn().await else {
        return;
    };

    let brief_id = "brf_1943a_sweep_regression_walking";
    let head_sha = "1111111111111111111111111111111111111111";
    let pr_number: u32 = 1954;

    // Write Walking (non-terminal) state to Redis.
    let walking_state = BriefStateRecord {
        brief_id: BriefId(brief_id.to_string()),
        state: BriefState::Walking {
            node_id: NodeId("ci-watcher-agentry".into()),
            evidence: Default::default(),
            run_data: RunData::None,
            retry: RetryBudget { attempt: 1, max: 3 },
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let state_json = serde_json::to_string(&walking_state).expect("serialize");
    let state_key = BriefId(brief_id.to_string()).key_state();
    let _: () = conn
        .set_ex(&state_key, &state_json, 120u64)
        .await
        .expect("write walking state");

    let server = MockServer::start().await;

    let pr_list = json!([{
        "number": pr_number,
        "head": {
            "ref": format!("auto/{brief_id}"),
            "sha": head_sha,
        },
        "mergeable": true,
    }]);
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/yg/agentry/pulls"))
        .respond_with(ResponseTemplate::new(200).set_body_json(pr_list))
        .mount(&server)
        .await;

    // Status and merge mocks — must NOT be called.
    Mock::given(method("GET"))
        .and(path(format!(
            "/api/v1/repos/yg/agentry/commits/{head_sha}/status"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"state": "success"})))
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    run_sweep_pass(&server.uri(), "test-token", &client, &mut conn).await;

    // No merge POST should have been sent.
    let requests = server.received_requests().await.unwrap_or_default();
    let merge_posts: Vec<_> = requests
        .iter()
        .filter(|r| r.method == wiremock::http::Method::POST && r.url.path().ends_with("/merge"))
        .collect();
    assert!(
        merge_posts.is_empty(),
        "Walking brief must NOT be merged by the sweep (race guard); got {merge_posts:#?}"
    );

    // Cleanup.
    let _: () = conn.del(&state_key).await.unwrap_or(());
}

/// A shipped brief whose combined status is still pending must not be merged —
/// CI has not gone green yet.
#[tokio::test]
async fn shipped_brief_with_pending_status_is_not_merged() {
    let Some(mut conn) = maybe_conn().await else {
        return;
    };

    let brief_id = "brf_1943a_sweep_regression_pending";
    let head_sha = "2222222222222222222222222222222222222222";
    let pr_number: u32 = 1955;

    let state_record = BriefStateRecord {
        brief_id: BriefId(brief_id.to_string()),
        state: BriefState::Shipped,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let state_json = serde_json::to_string(&state_record).expect("serialize");
    let state_key = BriefId(brief_id.to_string()).key_state();
    let _: () = conn
        .set_ex(&state_key, &state_json, 120u64)
        .await
        .expect("write state");

    let server = MockServer::start().await;

    let pr_list = json!([{
        "number": pr_number,
        "head": {
            "ref": format!("auto/{brief_id}"),
            "sha": head_sha,
        },
        "mergeable": true,
    }]);
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/yg/agentry/pulls"))
        .respond_with(ResponseTemplate::new(200).set_body_json(pr_list))
        .mount(&server)
        .await;

    // Combined status is still pending (CI has not resolved).
    Mock::given(method("GET"))
        .and(path(format!(
            "/api/v1/repos/yg/agentry/commits/{head_sha}/status"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"state": "pending"})))
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    run_sweep_pass(&server.uri(), "test-token", &client, &mut conn).await;

    let requests = server.received_requests().await.unwrap_or_default();
    let merge_posts: Vec<_> = requests
        .iter()
        .filter(|r| r.method == wiremock::http::Method::POST && r.url.path().ends_with("/merge"))
        .collect();
    assert!(
        merge_posts.is_empty(),
        "Shipped brief with pending CI must NOT be merged; got {merge_posts:#?}"
    );

    // Cleanup.
    let _: () = conn.del(&state_key).await.unwrap_or(());
}

/// A PR whose Gitea `mergeable` field is `false` must be skipped — even when
/// the brief is Shipped and the combined status is green. A POST to a
/// conflicted PR returns a non-transient error; the guard prevents the POST.
#[tokio::test]
async fn non_mergeable_pr_is_not_merged() {
    let Some(mut conn) = maybe_conn().await else {
        return;
    };

    let brief_id = "brf_1943a_sweep_regression_nonmergeable";
    let head_sha = "3333333333333333333333333333333333333333";
    let pr_number: u32 = 1957;

    // Write terminal-Shipped state.
    let state_record = BriefStateRecord {
        brief_id: BriefId(brief_id.to_string()),
        state: BriefState::Shipped,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let state_json = serde_json::to_string(&state_record).expect("serialize");
    let state_key = BriefId(brief_id.to_string()).key_state();
    let _: () = conn
        .set_ex(&state_key, &state_json, 120u64)
        .await
        .expect("write state");

    let server = MockServer::start().await;

    // PR has mergeable=false (conflicted or rebasing).
    let pr_list = json!([{
        "number": pr_number,
        "head": {
            "ref": format!("auto/{brief_id}"),
            "sha": head_sha,
        },
        "mergeable": false,
    }]);
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/yg/agentry/pulls"))
        .respond_with(ResponseTemplate::new(200).set_body_json(pr_list))
        .mount(&server)
        .await;

    // Status and merge endpoints must NOT be reached — the PR is filtered
    // before either check when `mergeable` is false.
    Mock::given(method("GET"))
        .and(path(format!(
            "/api/v1/repos/yg/agentry/commits/{head_sha}/status"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"state": "success"})))
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    run_sweep_pass(&server.uri(), "test-token", &client, &mut conn).await;

    let requests = server.received_requests().await.unwrap_or_default();
    let merge_posts: Vec<_> = requests
        .iter()
        .filter(|r| r.method == wiremock::http::Method::POST && r.url.path().ends_with("/merge"))
        .collect();
    assert!(
        merge_posts.is_empty(),
        "Non-mergeable PR (mergeable=false) must be skipped by the sweep; got {merge_posts:#?}"
    );

    // Cleanup.
    let _: () = conn.del(&state_key).await.unwrap_or(());
}

/// Walking brief variant of the non-mergeable guard: `mergeable=false` combined
/// with a non-terminal brief state — both guards independently prevent merge.
#[tokio::test]
async fn walking_brief_non_mergeable_pr_is_not_merged() {
    let Some(mut conn) = maybe_conn().await else {
        return;
    };

    let brief_id = "brf_1943a_sweep_regression_walking_nonmergeable";
    let head_sha = "4444444444444444444444444444444444444444";
    let pr_number: u32 = 1958;

    let walking_state = BriefStateRecord {
        brief_id: BriefId(brief_id.to_string()),
        state: BriefState::Walking {
            node_id: NodeId("ci-watcher-agentry".into()),
            evidence: Default::default(),
            run_data: RunData::None,
            retry: RetryBudget { attempt: 1, max: 3 },
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let state_json = serde_json::to_string(&walking_state).expect("serialize");
    let state_key = BriefId(brief_id.to_string()).key_state();
    let _: () = conn
        .set_ex(&state_key, &state_json, 120u64)
        .await
        .expect("write walking state");

    let server = MockServer::start().await;

    let pr_list = json!([{
        "number": pr_number,
        "head": {
            "ref": format!("auto/{brief_id}"),
            "sha": head_sha,
        },
        "mergeable": false,
    }]);
    Mock::given(method("GET"))
        .and(path("/api/v1/repos/yg/agentry/pulls"))
        .respond_with(ResponseTemplate::new(200).set_body_json(pr_list))
        .mount(&server)
        .await;

    let client = reqwest::Client::new();
    run_sweep_pass(&server.uri(), "test-token", &client, &mut conn).await;

    let requests = server.received_requests().await.unwrap_or_default();
    let merge_posts: Vec<_> = requests
        .iter()
        .filter(|r| r.method == wiremock::http::Method::POST && r.url.path().ends_with("/merge"))
        .collect();
    assert!(
        merge_posts.is_empty(),
        "Walking + non-mergeable PR must not be merged; got {merge_posts:#?}"
    );

    // Cleanup.
    let _: () = conn.del(&state_key).await.unwrap_or(());
}
