//! Contract test for [`RedisLessonStore`] (L1a of #790).
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` compiles it but never runs it without a Redis
//! dependency (mirroring `orchestrator-runtime/tests/dream_listener_test.rs`).
//! Each case pins its own dedicated Redis DB index + `FLUSHDB` so all four
//! may run in parallel without colliding on the shared `agentry:lessons:*`
//! keys.
//!
//! Run with:
//! `cargo test --package orchestrator-infra --test lesson_store_redis_test -- --ignored`.

use chrono::Duration;

use orchestrator_infra::lesson_store_redis::RedisLessonStore;
use orchestrator_infra::redis_io::connect;
use orchestrator_infra::RedisConfig;
use orchestrator_types::lessons::LessonStore;
use orchestrator_types::{now, BriefId, Lesson, LessonId, LessonKind, LessonStatus, Ts};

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

fn make_lesson(id: &str, summary: &str, discovered_at: Ts) -> Lesson {
    Lesson {
        id: LessonId(id.to_string()),
        kind: LessonKind::RepeatedFailure,
        summary: summary.to_string(),
        status: LessonStatus::Provisional,
        evidence: vec![BriefId("brf_test_evidence".to_string())],
        proposed_fence: None,
        discovered_at,
        superseded_by: None,
    }
}

/// (a) Round-trip: persist a Lesson, then `relevant_for` with a payload token
/// that appears in its summary returns exactly that Lesson.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn round_trip_persist_then_relevant_for() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 11);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut store =
        RedisLessonStore::new(connect(&RedisConfig::for_url(&url)).await.expect("connect"));
    let lesson = make_lesson("lsn_rt", "redis connection timeout orphan reaper", now());
    store.persist(&lesson).await.expect("persist");

    let got = store
        .relevant_for("investigate orphan timeout")
        .await
        .expect("relevant_for");
    assert_eq!(got.len(), 1, "expected exactly one match, got {got:?}");
    assert_eq!(got[0].id.0, "lsn_rt");
}

/// (b) Idempotency: persisting the same lesson id twice returns it once.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn idempotent_double_persist_returns_once() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 12);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut store =
        RedisLessonStore::new(connect(&RedisConfig::for_url(&url)).await.expect("connect"));
    let lesson = make_lesson("lsn_idem", "split brain duplicate corpus", now());
    store.persist(&lesson).await.expect("persist first");
    store.persist(&lesson).await.expect("persist second");

    let got = store
        .relevant_for("duplicate corpus audit")
        .await
        .expect("relevant_for");
    assert_eq!(
        got.len(),
        1,
        "double-persist of one id must not duplicate, got {got:?}"
    );
    assert_eq!(got[0].id.0, "lsn_idem");
}

/// (c) Ordering: two matching lessons with different `discovered_at` come back
/// newest-first.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn relevant_for_sorts_newest_first() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 13);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut store =
        RedisLessonStore::new(connect(&RedisConfig::for_url(&url)).await.expect("connect"));
    let older = make_lesson(
        "lsn_older",
        "ordering regression older",
        now() - Duration::seconds(3600),
    );
    let newer = make_lesson("lsn_newer", "ordering regression newer", now());
    store.persist(&older).await.expect("persist older");
    store.persist(&newer).await.expect("persist newer");

    let got = store
        .relevant_for("ordering regression sweep")
        .await
        .expect("relevant_for");
    assert_eq!(got.len(), 2, "both lessons should match, got {got:?}");
    assert_eq!(got[0].id.0, "lsn_newer", "most recent must come first");
    assert_eq!(got[1].id.0, "lsn_older");
}

/// (d) No-match: a payload with no overlapping tokens returns empty.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn no_overlapping_tokens_returns_empty() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 14);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut store =
        RedisLessonStore::new(connect(&RedisConfig::for_url(&url)).await.expect("connect"));
    let lesson = make_lesson("lsn_nomatch", "alpha bravo charlie delta", now());
    store.persist(&lesson).await.expect("persist");

    let got = store
        .relevant_for("zulu yankee whiskey")
        .await
        .expect("relevant_for");
    assert!(
        got.is_empty(),
        "expected empty for non-overlapping tokens, got {got:?}"
    );
}
