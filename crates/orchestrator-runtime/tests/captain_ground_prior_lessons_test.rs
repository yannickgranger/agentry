//! Integration tests for the `## Prior lessons` section appended by
//! `captain ground`. Drives `render_grounding_with_prior_lessons` through a
//! fake `LessonStore` (no redis): a store returning lessons renders the lesson
//! lines, an empty store renders the italic no-match line, and a store that
//! errors degrades to the same empty section rather than aborting grounding.
//! The redis-backed read path is covered by the live-redis
//! `captain_ground_lessons_read_test`; `MarkdownLessonsIndex`'s markdown scan
//! is covered by `lessons_markdown_test`.

use orchestrator_runtime::captain_ground::render_grounding_with_prior_lessons;
use orchestrator_types::{now, BriefId, Lesson, LessonId, LessonKind, LessonStatus, LessonStore};

const PRIOR_HEADING: &str = "## Prior lessons";
const NO_MATCH_LINE: &str = "*No prior lessons matched this directive.*";

/// Fake `LessonStore` whose `relevant_for` returns a fixed result — `Ok` with
/// a canned lesson list, or `Err` to exercise the graceful-degrade path.
struct FakeLessonStore(Result<Vec<Lesson>, String>);

#[async_trait::async_trait]
impl LessonStore for FakeLessonStore {
    async fn persist(&mut self, _lesson: &Lesson) -> Result<(), String> {
        Ok(())
    }

    async fn relevant_for(&self, _payload: &str) -> Result<Vec<Lesson>, String> {
        self.0.clone()
    }
}

fn sample_lesson() -> Lesson {
    Lesson {
        id: LessonId("lsn_test".into()),
        kind: LessonKind::RepeatedFailure,
        summary: "redis timeout during dispatch".into(),
        status: LessonStatus::Provisional,
        evidence: vec![BriefId("brf_work_100".into())],
        proposed_fence: None,
        discovered_at: now(),
        superseded_by: None,
    }
}

#[tokio::test]
async fn renders_prior_lessons_section_when_store_returns_lessons() {
    let store = FakeLessonStore(Ok(vec![sample_lesson()]));
    let sheet =
        render_grounding_with_prior_lessons("investigate redis pressure", &[], &[], &store).await;

    assert!(
        sheet.contains(PRIOR_HEADING),
        "expected `{PRIOR_HEADING}` heading in sheet:\n{sheet}"
    );
    assert!(
        sheet.contains("redis timeout"),
        "expected summary substring `redis timeout` in sheet:\n{sheet}"
    );
    assert!(
        sheet.contains("lsn_test"),
        "expected lesson id `lsn_test` in sheet:\n{sheet}"
    );
    assert!(
        !sheet.contains(NO_MATCH_LINE),
        "italic no-match line must not render when a lesson matched:\n{sheet}"
    );
}

#[tokio::test]
async fn renders_no_prior_lessons_message_when_store_empty() {
    let store = FakeLessonStore(Ok(Vec::new()));
    let sheet = render_grounding_with_prior_lessons("any directive here", &[], &[], &store).await;

    assert!(
        sheet.contains(PRIOR_HEADING),
        "expected `{PRIOR_HEADING}` heading even when store empty:\n{sheet}"
    );
    assert!(
        sheet.contains(NO_MATCH_LINE),
        "expected italic no-match line when no lessons matched:\n{sheet}"
    );
}

#[tokio::test]
async fn degrades_to_empty_section_when_store_errors() {
    let store = FakeLessonStore(Err("redis unreachable".into()));
    let sheet = render_grounding_with_prior_lessons("any directive here", &[], &[], &store).await;

    assert!(
        sheet.contains(PRIOR_HEADING),
        "expected `{PRIOR_HEADING}` heading even when store errors:\n{sheet}"
    );
    assert!(
        sheet.contains(NO_MATCH_LINE),
        "store error must degrade to the empty no-match section:\n{sheet}"
    );
}
