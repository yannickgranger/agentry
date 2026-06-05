//! Integration tests for the post-mortem-clusterer real clustering logic
//! (#600). Drives `cluster_and_persist_lesson` against a live Redis pinned
//! to a per-test logical DB index so the four scenarios can run in
//! parallel without colliding on the hardcoded `agentry:verdicts` /
//! `agentry:brief:<id>:state` keys.
//!
//! Persistence is exercised through an in-memory [`LessonStore`] double
//! (`CapturingLessonStore`) that captures the persisted typed `Lesson`,
//! so the assertions read the typed record directly instead of parsing a
//! markdown file. The double is FAITHFUL: `relevant_for` filters the
//! captured Vec via the shared `lesson_matches` / `lessons_tokenize`
//! predicate, sorted by `discovered_at` descending — not a no-op.
//!
//! Live-Redis: gates on `AGENTRY_REDIS__URL` (NOT `#[ignore]`d — the
//! behavior-anchor-verifier runs these tests without `--ignored`; an ignored
//! test would read as a vacuous pass). When `AGENTRY_REDIS__URL` is absent the
//! test early-returns PASS, keeping CI / reviewer-mechanical / the coder
//! container green; the verifier substrate always provides redis via
//! `AgentRole.container_redis_url`, so that branch is never taken there.
//!
//! Run with:
//! `AGENTRY_REDIS__URL=redis://127.0.0.1:6380 cargo test --package agentry-role-runtime --test post_mortem_clusterer_test`.

use std::time::Duration;

use async_trait::async_trait;

use agentry_role_runtime::post_mortem_clusterer::cluster_and_persist_lesson;
use orchestrator_infra::{redis_io, RedisConfig};
use orchestrator_types::lessons::{
    lesson_matches, lessons_tokenize, Lesson, LessonKind, LessonStore,
};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::{now, BriefId, LessonStatus, Verdict, VerdictKind};
use redis::AsyncCommands;

fn base_redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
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

/// In-memory [`LessonStore`] double. Captures every persisted `Lesson` in a
/// Vec — `persist` upserts by id (overwrite, not duplicate) — and
/// `relevant_for` filters the captured records via the shared
/// [`lesson_matches`] / [`lessons_tokenize`] predicate sorted by
/// `discovered_at` descending, exactly as the redis adapter does. Faithful,
/// not a no-op: both methods read/write the captured state.
#[derive(Default)]
struct CapturingLessonStore {
    lessons: Vec<Lesson>,
}

#[async_trait]
impl LessonStore for CapturingLessonStore {
    async fn persist(&mut self, lesson: &Lesson) -> Result<(), String> {
        if let Some(slot) = self.lessons.iter_mut().find(|l| l.id == lesson.id) {
            *slot = lesson.clone();
        } else {
            self.lessons.push(lesson.clone());
        }
        Ok(())
    }

    async fn relevant_for(&self, payload: &str) -> Result<Vec<Lesson>, String> {
        let tokens = lessons_tokenize(payload);
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let mut matches: Vec<Lesson> = self
            .lessons
            .iter()
            .filter(|l| lesson_matches(l, &tokens))
            .cloned()
            .collect();
        matches.sort_by(|a, b| b.discovered_at.cmp(&a.discovered_at));
        Ok(matches)
    }
}

fn single_captured(store: &CapturingLessonStore) -> &Lesson {
    assert_eq!(
        store.lessons.len(),
        1,
        "expected exactly one persisted lesson, got {}",
        store.lessons.len()
    );
    &store.lessons[0]
}

#[tokio::test(flavor = "current_thread")]
async fn cluster_threshold_met_emits_repeatedfailure_with_all_evidence() {
    let Some(base) = base_redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis post-mortem-clusterer test");
        return;
    };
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

    // Clock-skew margin only, NOT a completion poll: the verdicts above are
    // already awaited (landed); this guards the production `at < cutoff`
    // check against client/server clock skew flapping the comparison — there
    // is no async outcome to observe here. Producer-side removal (inject the
    // cutoff instead of reading wall-clock) tracked as a follow-up to #1394.
    // allow-sleep: exception (c), boundary_signaling.md INV-boundary_signaling-no-bare-sleep (#1394).
    tokio::time::sleep(Duration::from_millis(50)).await;

    let mut store = CapturingLessonStore::default();
    let lesson_id = cluster_and_persist_lesson(&mut conn, &mut store, &ids[0])
        .await
        .expect("cluster_and_persist_lesson");

    let lesson = single_captured(&store);
    assert_eq!(
        lesson.id, lesson_id,
        "returned LessonId must match the persisted lesson"
    );
    assert_eq!(
        lesson.kind,
        LessonKind::RepeatedFailure,
        "cluster path must emit RepeatedFailure"
    );
    assert!(
        lesson.summary.contains("budget_exhausted"),
        "summary missing discriminant: {}",
        lesson.summary
    );
    assert!(
        !lesson.summary.contains("isolated"),
        "cluster summary should not say 'isolated': {}",
        lesson.summary
    );
    assert_eq!(
        lesson.evidence.len(),
        3,
        "expected 3 evidence ids, got {:?}",
        lesson.evidence
    );
    for id in &ids {
        assert!(
            lesson.evidence.contains(id),
            "evidence missing {}: {:?}",
            id.0,
            lesson.evidence
        );
    }
    assert_eq!(
        lesson.status,
        LessonStatus::Accepted,
        "Slice A dummy council must land lesson as accepted, got: {:?}",
        lesson.status
    );
}

#[tokio::test(flavor = "current_thread")]
async fn cluster_threshold_not_met_emits_isolated() {
    let Some(base) = base_redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis post-mortem-clusterer test");
        return;
    };
    let url = url_for_db(&base, 5);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_solo".into());
    let v = Verdict::new(id.clone(), VerdictKind::Failed);
    xadd_verdict(&mut conn, &v).await;
    write_failed_state(&mut conn, &id, Reason::BudgetExhausted).await;

    let mut store = CapturingLessonStore::default();
    cluster_and_persist_lesson(&mut conn, &mut store, &id)
        .await
        .expect("cluster_and_persist_lesson");

    let lesson = single_captured(&store);
    assert_eq!(lesson.kind, LessonKind::RepeatedFailure);
    assert!(
        lesson.summary.contains("isolated"),
        "summary missing 'isolated': {}",
        lesson.summary
    );
    assert_eq!(lesson.evidence, vec![id.clone()]);
    assert_eq!(
        lesson.status,
        LessonStatus::Accepted,
        "Slice A dummy council must land lesson as accepted, got: {:?}",
        lesson.status
    );
}

#[tokio::test(flavor = "current_thread")]
async fn distinct_reasons_dont_cluster() {
    let Some(base) = base_redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis post-mortem-clusterer test");
        return;
    };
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

    let mut store = CapturingLessonStore::default();
    cluster_and_persist_lesson(&mut conn, &mut store, &trigger)
        .await
        .expect("cluster_and_persist_lesson");

    let lesson = single_captured(&store);
    assert!(
        lesson.summary.contains("isolated"),
        "distinct-reason trigger should be isolated: {}",
        lesson.summary
    );
    assert_eq!(
        lesson.evidence,
        vec![trigger.clone()],
        "evidence should only contain the trigger when reasons differ"
    );
    assert_eq!(
        lesson.status,
        LessonStatus::Accepted,
        "Slice A dummy council must land lesson as accepted, got: {:?}",
        lesson.status
    );
}

#[tokio::test(flavor = "current_thread")]
async fn missing_state_for_failed_brief_falls_back_isolated() {
    let Some(base) = base_redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis post-mortem-clusterer test");
        return;
    };
    let url = url_for_db(&base, 7);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_no_state".into());
    xadd_verdict(&mut conn, &Verdict::new(id.clone(), VerdictKind::Failed)).await;
    // Deliberately do NOT write the :state key.

    let mut store = CapturingLessonStore::default();
    cluster_and_persist_lesson(&mut conn, &mut store, &id)
        .await
        .expect("cluster_and_persist_lesson");

    let lesson = single_captured(&store);
    assert!(
        lesson.summary.contains("isolated"),
        "missing :state must produce isolated lesson: {}",
        lesson.summary
    );
    assert_eq!(lesson.evidence, vec![id.clone()]);
    assert_eq!(
        lesson.status,
        LessonStatus::Accepted,
        "Slice A dummy council must land lesson as accepted, got: {:?}",
        lesson.status
    );
}

#[tokio::test(flavor = "current_thread")]
async fn lesson_lands_accepted_via_council_when_evidence_non_empty_and_clean_fence() {
    // Slice B of #601: the heuristic 3-lens council (root_cause_analyst,
    // anti_bias_auditor, fence_effectiveness_reviewer) unanimously accepts
    // a Lesson whose evidence is non-empty AND whose proposed_fence is None
    // (the default for the #600 RepeatedFailure cluster path). The Lesson
    // therefore persists with status: accepted.
    let Some(base) = base_redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis post-mortem-clusterer test");
        return;
    };
    let url = url_for_db(&base, 8);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_council_accept".into());
    xadd_verdict(&mut conn, &Verdict::new(id.clone(), VerdictKind::Failed)).await;
    write_failed_state(&mut conn, &id, Reason::BudgetExhausted).await;

    let mut store = CapturingLessonStore::default();
    cluster_and_persist_lesson(&mut conn, &mut store, &id)
        .await
        .expect("cluster_and_persist_lesson");

    let lesson = single_captured(&store);
    assert_eq!(
        lesson.status,
        LessonStatus::Accepted,
        "heuristic council must unanimously accept (non-empty evidence + None fence), got: {:?}",
        lesson.status
    );
}

#[tokio::test(flavor = "current_thread")]
async fn proposer_attaches_fence_when_accepted_and_none() {
    // Slice A of #602: an Accepted Lesson whose summary does NOT trip any
    // anti-bias pattern (no 'timeout', no 'retry', no 'catch') must have a
    // candidate fence drafted and attached by the inline fence-proposer.
    let Some(base) = base_redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis post-mortem-clusterer test");
        return;
    };
    let url = url_for_db(&base, 9);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_normal_accept".into());
    xadd_verdict(&mut conn, &Verdict::new(id.clone(), VerdictKind::Failed)).await;
    write_failed_state(&mut conn, &id, Reason::BudgetExhausted).await;

    let mut store = CapturingLessonStore::default();
    cluster_and_persist_lesson(&mut conn, &mut store, &id)
        .await
        .expect("cluster_and_persist_lesson");

    let lesson = single_captured(&store);
    assert_eq!(
        lesson.status,
        LessonStatus::Accepted,
        "expected accepted, got: {:?}",
        lesson.status
    );
    let fence = lesson
        .proposed_fence
        .as_deref()
        .expect("fence-proposer must attach a candidate fence to an Accepted Lesson");
    assert!(
        fence.contains("cypher rule"),
        "expected RepeatedFailure cypher-rule fence, got: {fence}"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn proposer_leaves_none_when_anti_bias_caught() {
    // Slice A of #602: when the drafted candidate trips an anti-bias pattern
    // (here: the brief id contains 'timeout', so the summary contains 'timeout',
    // which triggers the timeout-bump heuristic and the TimeoutIncrease check),
    // the proposer rejects the candidate and leaves proposed_fence: None.
    let Some(base) = base_redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis post-mortem-clusterer test");
        return;
    };
    let url = url_for_db(&base, 10);
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    flushdb(&mut conn).await;

    let id = BriefId("brf_timeout_anti_bias".into());
    xadd_verdict(&mut conn, &Verdict::new(id.clone(), VerdictKind::Failed)).await;
    write_failed_state(&mut conn, &id, Reason::BudgetExhausted).await;

    let mut store = CapturingLessonStore::default();
    cluster_and_persist_lesson(&mut conn, &mut store, &id)
        .await
        .expect("cluster_and_persist_lesson");

    let lesson = single_captured(&store);
    assert_eq!(
        lesson.status,
        LessonStatus::Accepted,
        "expected accepted, got: {:?}",
        lesson.status
    );
    assert!(
        lesson.summary.contains("timeout"),
        "test setup: summary must contain 'timeout' to trigger the anti-bias path, got: {}",
        lesson.summary
    );
    assert_eq!(
        lesson.proposed_fence, None,
        "anti-bias gate must reject the timeout-bump candidate and leave proposed_fence: None"
    );
}
