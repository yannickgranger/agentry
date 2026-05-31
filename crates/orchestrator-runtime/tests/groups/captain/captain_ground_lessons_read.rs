//! Integration test for the captain ground prior-lessons READ through a
//! `LessonStore` — the redis-backed `RedisLessonStore`. This is the live-path
//! counterpart of the dreaming post-mortem WRITE: the captain reads exactly the
//! corpus dreams persist, closing the dream->lesson loop (#790).
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` pass stays green without a Redis dependency.
//! Pins itself to a dedicated Redis DB index (`/7`) and FLUSHDBs first so it
//! does not collide with other live-redis tests on the shared
//! `agentry:lessons:*` keys.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test captain_ground_lessons_read_test -- --ignored`.

use orchestrator_infra::lesson_store_redis::RedisLessonStore;
use orchestrator_infra::redis_io::connect;
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::captain_ground::render_grounding_with_prior_lessons;
use orchestrator_types::{now, BriefId, Lesson, LessonId, LessonKind, LessonStatus, LessonStore};

fn base_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// Append `/<db>` to the base URL, replacing any existing trailing `/<digits>`
/// so this test owns its own logical DB namespace (mirrors
/// `dream_listener_test`).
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

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn ground_reads_prior_lessons_through_store() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 7);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    // Distinctive token so the directive can match this lesson and nothing else.
    let token = "flibbertoken9000";
    let lesson_id = "lsn_test_ground_read";
    let lesson = Lesson {
        id: LessonId(lesson_id.to_string()),
        kind: LessonKind::RepeatedFailure,
        summary: format!("{token} recurring dispatch failure"),
        status: LessonStatus::Provisional,
        evidence: vec![BriefId("brf_work_790".into())],
        proposed_fence: None,
        discovered_at: now(),
        superseded_by: None,
    };

    let store_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let mut store = RedisLessonStore::new(store_conn);
    store.persist(&lesson).await.expect("persist lesson");

    // A directive sharing the distinctive token surfaces the lesson.
    let directive = format!("investigate {token} regression in dispatch");
    let sheet = render_grounding_with_prior_lessons(&directive, &[], &[], &store).await;
    assert!(
        sheet.contains("## Prior lessons"),
        "expected prior-lessons heading:\n{sheet}"
    );
    assert!(
        sheet.contains(&lesson.summary),
        "expected lesson summary in the rendered section:\n{sheet}"
    );
    assert!(
        sheet.contains(lesson_id),
        "expected lesson id in the rendered section:\n{sheet}"
    );

    // A payload sharing no tokens with the lesson renders the empty no-match
    // section (the "no relevant lessons" rendering).
    let sheet_empty =
        render_grounding_with_prior_lessons("zzzznomatch unrelated payload", &[], &[], &store)
            .await;
    assert!(
        sheet_empty.contains("## Prior lessons"),
        "expected prior-lessons heading even when empty:\n{sheet_empty}"
    );
    assert!(
        sheet_empty.contains("*No prior lessons matched this directive.*"),
        "expected italic no-match line for a non-matching payload:\n{sheet_empty}"
    );
}
