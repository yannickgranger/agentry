//! Integration tests for the post-mortem-clusterer real clustering logic
//! (#600). Drives `cluster_and_write_lesson` against a live Redis pinned
//! to a per-test logical DB index so the four scenarios can run in
//! parallel without colliding on the hardcoded `agentry:verdicts` /
//! `agentry:brief:<id>:state` keys.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so
//! the workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Mirrors `crates/orchestrator-runtime/tests/dream_listener_test.rs`.
//!
//! Run with:
//! `AGENTRY_TEST_REDIS_URL=redis://127.0.0.1:6380 cargo test --package agentry-role-runtime --test post_mortem_clusterer_test -- --ignored`.

use std::fs;
use std::time::Duration;

use agentry_role_runtime::post_mortem_clusterer::cluster_and_write_lesson;
use orchestrator_infra::{redis_io, RedisConfig};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::{now, BriefId, Verdict, VerdictKind};
use redis::AsyncCommands;
use tempfile::TempDir;

fn base_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// Append `/<db>` to the base URL, replacing any existing trailing
/// `/<digits>` so each test owns its own logical DB namespace.
fn url_for_db(base: &str, db: u8) -> String {
    let trimmed = base.trim_end_matches('/');
    let stripped = trimmed
        .rsplit_once('/')
        .filter(|(_, tail)| tail.chars().all(|c| c.is_ascii_digit()) && !tail.is_empty())
        .map_or(trimmed, |(head, _)| head);
    format!("{stripped}/{db}")
}

async fn flushdb(conn: &mut redis::aio::ConnectionManager) {
    let _: redis::Value = redis::cmd("FLUSHDB")
        .query_async(conn)
        .await
        .expect("FLUSHDB");
}

async fn xadd_verdict(conn: &mut redis::aio::ConnectionManager, v: &Verdict) -> String {
    let body = serde_json::to_string(v).expect("serialize verdict");
    conn.xadd::<_, _, _, _, String>("agentry:verdicts", "*", &[("verdict", body.as_str())])
        .await
        .expect("xadd verdict")
}

async fn write_failed_state(
    conn: &mut redis::aio::ConnectionManager,
    brief_id: &BriefId,
    reason: Reason,
) {
    let record = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: BriefState::Failed { reason },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let body = serde_json::to_string(&record).expect("serialize state record");
    let key = format!("agentry:brief:{}:state", brief_id.0);
    let _: () = conn.set(&key, body).await.expect("SET state");
}

fn read_lesson_summary(path: &std::path::Path) -> (String, Vec<String>, String) {
    let body = fs::read_to_string(path).expect("read lesson body");
    let after = body.strip_prefix("---\n").expect("leading delim");
    let close = after
        .find("\n---\n")
        .or_else(|| after.find("\n---"))
        .expect("closing delim");
    let frontmatter = &after[..close];
    let mut summary = String::new();
    let mut status = String::new();
    let mut evidence: Vec<String> = Vec::new();
    let mut in_evidence = false;
    for line in frontmatter.lines() {
        if let Some(rest) = line.strip_prefix("summary: ") {
            summary = rest.trim_matches('"').to_string();
            in_evidence = false;
        } else if let Some(rest) = line.strip_prefix("status: ") {
            status = rest.to_string();
            in_evidence = false;
        } else if line == "evidence:" {
            in_evidence = true;
        } else if in_evidence {
            if let Some(item) = line.strip_prefix("  - ") {
                evidence.push(item.to_string());
            } else {
                in_evidence = false;
            }
        }
    }
    (summary, evidence, status)
}

fn read_proposed_fence(path: &std::path::Path) -> Option<String> {
    let body = fs::read_to_string(path).expect("read lesson body");
    for line in body.lines() {
        if let Some(rest) = line.strip_prefix("proposed_fence: ") {
            return Some(rest.trim_matches('"').to_string());
        }
    }
    None
}

fn single_lesson_path(workspace: &std::path::Path) -> std::path::PathBuf {
    let lessons_dir = workspace.join("lessons");
    assert!(lessons_dir.is_dir(), "lessons/ dir not created");
    let entries: Vec<_> = fs::read_dir(&lessons_dir)
        .expect("read_dir")
        .filter_map(Result::ok)
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.to_string_lossy() == "md")
        })
        .collect();
    assert_eq!(entries.len(), 1, "expected exactly one .md file");
    entries[0].path()
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn cluster_threshold_met_emits_repeatedfailure_with_all_evidence() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 4);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let ids = [
        BriefId("brf_cluster_a".into()),
        BriefId("brf_cluster_b".into()),
        BriefId("brf_cluster_c".into()),
    ];
    for id in &ids {
        let v = Verdict::new(id.clone(), VerdictKind::Failed);
        xadd_verdict(&mut conn, &v).await;
        write_failed_state(&mut conn, id, Reason::BudgetExhausted).await;
    }

    // Small sleep to ensure verdicts land before XREVRANGE — write order
    // matters for cutoff but in practice it's the same wall-clock; this
    // is here only to defend against clock-skew between client and
    // server flapping the `at < cutoff` check.
    tokio::time::sleep(Duration::from_millis(50)).await;

    let workspace = TempDir::new().expect("tempdir");
    let path = cluster_and_write_lesson(workspace.path(), &mut conn, &ids[0])
        .await
        .expect("cluster_and_write_lesson");

    let on_disk = single_lesson_path(workspace.path());
    assert_eq!(on_disk, path);
    let (summary, evidence, status) = read_lesson_summary(&path);
    assert!(
        summary.contains("budget_exhausted"),
        "summary missing discriminant: {summary}"
    );
    assert!(
        !summary.contains("isolated"),
        "cluster summary should not say 'isolated': {summary}"
    );
    assert_eq!(
        evidence.len(),
        3,
        "expected 3 evidence ids, got {evidence:?}"
    );
    for id in &ids {
        assert!(
            evidence.contains(&id.0),
            "evidence missing {id}: {evidence:?}",
            id = id.0
        );
    }
    assert_eq!(
        status, "accepted",
        "Slice A dummy council must land lesson as accepted, got: {status}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn cluster_threshold_not_met_emits_isolated() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 5);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_solo".into());
    let v = Verdict::new(id.clone(), VerdictKind::Failed);
    xadd_verdict(&mut conn, &v).await;
    write_failed_state(&mut conn, &id, Reason::BudgetExhausted).await;

    let workspace = TempDir::new().expect("tempdir");
    let path = cluster_and_write_lesson(workspace.path(), &mut conn, &id)
        .await
        .expect("cluster_and_write_lesson");

    let on_disk = single_lesson_path(workspace.path());
    assert_eq!(on_disk, path);
    let (summary, evidence, status) = read_lesson_summary(&path);
    assert!(
        summary.contains("isolated"),
        "summary missing 'isolated': {summary}"
    );
    assert_eq!(evidence, vec![id.0]);
    assert_eq!(
        status, "accepted",
        "Slice A dummy council must land lesson as accepted, got: {status}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn distinct_reasons_dont_cluster() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 6);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let trigger = BriefId("brf_mixed_a".into());
    xadd_verdict(
        &mut conn,
        &Verdict::new(trigger.clone(), VerdictKind::Failed),
    )
    .await;
    write_failed_state(&mut conn, &trigger, Reason::BudgetExhausted).await;

    let b = BriefId("brf_mixed_b".into());
    xadd_verdict(&mut conn, &Verdict::new(b.clone(), VerdictKind::Failed)).await;
    write_failed_state(
        &mut conn,
        &b,
        Reason::AcceptanceFailed {
            detail: "verifier rejected".into(),
        },
    )
    .await;

    let c = BriefId("brf_mixed_c".into());
    xadd_verdict(&mut conn, &Verdict::new(c.clone(), VerdictKind::Failed)).await;
    write_failed_state(
        &mut conn,
        &c,
        Reason::ContainerSHAStaleness {
            daemon_sha: "deadbeef".into(),
            runner_sha: "cafef00d".into(),
        },
    )
    .await;

    let workspace = TempDir::new().expect("tempdir");
    let path = cluster_and_write_lesson(workspace.path(), &mut conn, &trigger)
        .await
        .expect("cluster_and_write_lesson");

    let (summary, evidence, status) = read_lesson_summary(&path);
    assert!(
        summary.contains("isolated"),
        "distinct-reason trigger should be isolated: {summary}"
    );
    assert_eq!(
        evidence,
        vec![trigger.0],
        "evidence should only contain the trigger when reasons differ"
    );
    assert_eq!(
        status, "accepted",
        "Slice A dummy council must land lesson as accepted, got: {status}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn missing_state_for_failed_brief_falls_back_isolated() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 7);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_no_state".into());
    xadd_verdict(&mut conn, &Verdict::new(id.clone(), VerdictKind::Failed)).await;
    // Deliberately do NOT write the :state key.

    let workspace = TempDir::new().expect("tempdir");
    let path = cluster_and_write_lesson(workspace.path(), &mut conn, &id)
        .await
        .expect("cluster_and_write_lesson");

    let (summary, evidence, status) = read_lesson_summary(&path);
    assert!(
        summary.contains("isolated"),
        "missing :state must produce isolated lesson: {summary}"
    );
    assert_eq!(evidence, vec![id.0]);
    assert_eq!(
        status, "accepted",
        "Slice A dummy council must land lesson as accepted, got: {status}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn lesson_lands_accepted_via_council_when_evidence_non_empty_and_clean_fence() {
    // Slice B of #601: the heuristic 3-lens council (root_cause_analyst,
    // anti_bias_auditor, fence_effectiveness_reviewer) unanimously accepts
    // a Lesson whose evidence is non-empty AND whose proposed_fence is None
    // (the default for the #600 RepeatedFailure cluster path). The Lesson
    // therefore lands on disk with status: accepted.
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 8);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_council_accept".into());
    xadd_verdict(&mut conn, &Verdict::new(id.clone(), VerdictKind::Failed)).await;
    write_failed_state(&mut conn, &id, Reason::BudgetExhausted).await;

    let workspace = TempDir::new().expect("tempdir");
    let path = cluster_and_write_lesson(workspace.path(), &mut conn, &id)
        .await
        .expect("cluster_and_write_lesson");

    let (_summary, _evidence, status) = read_lesson_summary(&path);
    assert_eq!(
        status, "accepted",
        "heuristic council must unanimously accept (non-empty evidence + None fence), got: {status}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn proposer_attaches_fence_when_accepted_and_none() {
    // Slice A of #602: an Accepted Lesson whose summary does NOT trip any
    // anti-bias pattern (no 'timeout', no 'retry', no 'catch') must have a
    // candidate fence drafted and attached by the inline fence-proposer.
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 9);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_normal_accept".into());
    xadd_verdict(&mut conn, &Verdict::new(id.clone(), VerdictKind::Failed)).await;
    write_failed_state(&mut conn, &id, Reason::BudgetExhausted).await;

    let workspace = TempDir::new().expect("tempdir");
    let path = cluster_and_write_lesson(workspace.path(), &mut conn, &id)
        .await
        .expect("cluster_and_write_lesson");

    let (_summary, _evidence, status) = read_lesson_summary(&path);
    assert_eq!(status, "accepted", "expected accepted, got: {status}");
    let fence = read_proposed_fence(&path)
        .expect("fence-proposer must attach a candidate fence to an Accepted Lesson");
    assert!(
        fence.contains("cypher rule"),
        "expected RepeatedFailure cypher-rule fence, got: {fence}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn proposer_leaves_none_when_anti_bias_caught() {
    // Slice A of #602: when the drafted candidate trips an anti-bias pattern
    // (here: the brief id contains 'timeout', so the summary contains 'timeout',
    // which triggers the timeout-bump heuristic and the TimeoutIncrease check),
    // the proposer rejects the candidate and leaves proposed_fence: None.
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 10);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_timeout_anti_bias".into());
    xadd_verdict(&mut conn, &Verdict::new(id.clone(), VerdictKind::Failed)).await;
    write_failed_state(&mut conn, &id, Reason::BudgetExhausted).await;

    let workspace = TempDir::new().expect("tempdir");
    let path = cluster_and_write_lesson(workspace.path(), &mut conn, &id)
        .await
        .expect("cluster_and_write_lesson");

    let (summary, _evidence, status) = read_lesson_summary(&path);
    assert_eq!(status, "accepted", "expected accepted, got: {status}");
    assert!(
        summary.contains("timeout"),
        "test setup: summary must contain 'timeout' to trigger the anti-bias path, got: {summary}"
    );
    assert_eq!(
        read_proposed_fence(&path),
        None,
        "anti-bias gate must reject the timeout-bump candidate and leave proposed_fence: None"
    );
}
