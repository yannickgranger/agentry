//! Regression tests for the bookkeeping-brief segregation in the dashboard
//! history view (issue #1775).
//!
//! Two layers of coverage:
//!
//! ## Deterministic unit tests (no Redis)
//!
//! `count_work_brief_verdicts_*` — exercise the `!r.bookkeeping` guard in the
//! count loop directly, using synthetic `(bool, kind)` pairs. These prove that
//! the filter guard fires correctly for shipped/failed bookkeeping rows without
//! requiring any infrastructure.
//!
//! ## Integration tests (require `AGENTRY_TEST_REDIS_URL`)
//!
//! Drive the live `/` route via `tower::ServiceExt::oneshot` against a real
//! `DashboardStore`. Verify that a `brf_idx_*` brief carries the "bookkeeping"
//! badge and that a work brief renders the emerald "shipped" badge — not the
//! bookkeeping badge — confirming the predicate selects only `brf_idx_*` ids.

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use orchestrator_dashboard::routes::views;
use orchestrator_dashboard::routes::views::count_work_brief_verdicts;
use orchestrator_dashboard::store::DashboardStore;
use orchestrator_dashboard::AppState;
use orchestrator_infra::config::Config;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord};
use orchestrator_types::BriefId;
use redis::AsyncCommands;
use serde_json::json;
use std::sync::Arc;
use tower::ServiceExt;

fn redis_url_or_skip() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

async fn body_string(body: Body) -> String {
    let bytes = to_bytes(body, 4 * 1024 * 1024).await.expect("body bytes");
    String::from_utf8(bytes.to_vec()).expect("utf8")
}

async fn seed_shipped(conn: &mut redis::aio::ConnectionManager, brief_id: &str) {
    let record = BriefStateRecord {
        brief_id: BriefId(brief_id.to_string()),
        state: BriefState::Shipped,
        parent_brief_id: None,
        composition_role: None,
        at: chrono::Utc::now(),
    };
    let body = json!({
        "id": brief_id,
        "topology": { "name": "test-topology", "version": 1 },
        "submitted_at": "2026-05-10T00:00:00Z",
    });
    let _: () = conn
        .set(
            format!("agentry:brief:{brief_id}:state"),
            serde_json::to_string(&record).expect("serialize record"),
        )
        .await
        .expect("set state");
    let _: () = conn
        .set(format!("agentry:brief:{brief_id}:body"), body.to_string())
        .await
        .expect("set body");
}

async fn cleanup(conn: &mut redis::aio::ConnectionManager, brief_id: &str) {
    let _: () = conn
        .del(format!("agentry:brief:{brief_id}:state"))
        .await
        .unwrap_or(());
    let _: () = conn
        .del(format!("agentry:brief:{brief_id}:body"))
        .await
        .unwrap_or(());
}

fn fresh_id(tag: &str) -> String {
    format!(
        "brf_test_bk_{tag}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

fn router_for(state: AppState) -> Router {
    Router::new()
        .route("/", get(views::index))
        .with_state(state)
}

async fn fetch_index(app: Router) -> (StatusCode, String) {
    let res = app
        .oneshot(
            Request::builder()
                .uri("/")
                .body(Body::empty())
                .expect("build request"),
        )
        .await
        .expect("router call");
    let status = res.status();
    let body = body_string(res.into_body()).await;
    (status, body)
}

/// A `brf_idx_*` companion brief must render with the muted bookkeeping badge
/// so operators can distinguish it from work briefs at a glance.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bookkeeping_brief_carries_bookkeeping_badge() {
    let Some(url) = redis_url_or_skip() else {
        eprintln!("AGENTRY_TEST_REDIS_URL not set — skipping bookkeeping badge test");
        return;
    };
    let store = DashboardStore::new(&orchestrator_infra::RedisConfig::for_url(&url))
        .await
        .expect("store");
    let client = redis::Client::open(url.as_str()).expect("client");
    let mut conn = redis::aio::ConnectionManager::new(client)
        .await
        .expect("conn");

    let work_id = fresh_id("badge");
    let idx_id = format!("brf_idx_{work_id}_1748000000");
    seed_shipped(&mut conn, &idx_id).await;

    let app = router_for(AppState {
        store,
        webhook_secret: None,
        forge_host: None,
        cfg: Arc::new(Config::default()),
    });
    let (status, body) = fetch_index(app).await;
    cleanup(&mut conn, &idx_id).await;

    assert_eq!(status, StatusCode::OK, "index must return 200");
    assert!(
        body.contains(&idx_id),
        "seeded brf_idx_ brief must appear in the rendered history"
    );
    // The bookkeeping row renders: href="/brief/{id}">{id}</a>\n  <span ...>bookkeeping</span>
    let anchor = format!(r#"href="/brief/{idx_id}">{idx_id}</a>"#);
    let anchor_pos = body
        .find(&anchor)
        .expect("brf_idx_ brief anchor must appear in history HTML");
    let after_anchor = &body[anchor_pos..];
    assert!(
        after_anchor.contains("bookkeeping"),
        "the row immediately after the brf_idx_ anchor must contain the bookkeeping badge"
    );
}

/// A shipped work brief must render with the normal emerald shipped badge, not
/// the bookkeeping badge — confirming the predicate fires only on `brf_idx_*`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_brief_renders_shipped_badge_not_bookkeeping() {
    let Some(url) = redis_url_or_skip() else {
        eprintln!("AGENTRY_TEST_REDIS_URL not set — skipping work-brief badge test");
        return;
    };
    let store = DashboardStore::new(&orchestrator_infra::RedisConfig::for_url(&url))
        .await
        .expect("store");
    let client = redis::Client::open(url.as_str()).expect("client");
    let mut conn = redis::aio::ConnectionManager::new(client)
        .await
        .expect("conn");

    let work_id = fresh_id("work");
    seed_shipped(&mut conn, &work_id).await;

    let app = router_for(AppState {
        store,
        webhook_secret: None,
        forge_host: None,
        cfg: Arc::new(Config::default()),
    });
    let (status, body) = fetch_index(app).await;
    cleanup(&mut conn, &work_id).await;

    assert_eq!(status, StatusCode::OK, "index must return 200");
    assert!(
        body.contains(&work_id),
        "seeded work brief must appear in the rendered history"
    );
    // Work row renders: href="/brief/{id}">{id}</a>\n  <span ...bg-emerald-900...>shipped</span>
    let anchor = format!(r#"href="/brief/{work_id}">{work_id}</a>"#);
    let anchor_pos = body
        .find(&anchor)
        .expect("work brief anchor must appear in history HTML");
    let row_html = &body[anchor_pos..anchor_pos.saturating_add(300)];
    assert!(
        row_html.contains("emerald"),
        "shipped work brief must render the emerald badge, not bookkeeping; row: {row_html}"
    );
    assert!(
        !row_html.contains("bookkeeping"),
        "shipped work brief must not render the bookkeeping badge; row: {row_html}"
    );
}

// ---------------------------------------------------------------------------
// Deterministic tally-exclusion tests — no Redis required
//
// These tests exercise `count_work_brief_verdicts` directly with synthetic
// `(bookkeeping, kind)` pairs, proving the `!bk` filter guard fires correctly
// without touching any infrastructure.  They pin the invariant that BLOCKER #2
// requires: a brf_idx_* row with kind="shipped" must NOT inflate the shipped
// count, and the result must read as "0 shipped" (equivalent zero).
// ---------------------------------------------------------------------------

#[test]
fn bookkeeping_shipped_not_counted_in_shipped_tally() {
    // One bookkeeping shipped row + one work shipped row → shipped tally = 1 (not 2).
    let rows = [(true, "shipped"), (false, "shipped")];
    let (shipped, failed, walking, submitted) = count_work_brief_verdicts(&rows);
    assert_eq!(
        shipped, 1,
        "brf_idx_ shipped must not inflate the shipped count; got {shipped}"
    );
    assert_eq!(failed, 0);
    assert_eq!(walking, 0);
    assert_eq!(submitted, 0);
}

#[test]
fn all_bookkeeping_shipped_shows_zero_in_tally() {
    // Only bookkeeping shipped rows → shipped tally = 0 (the '0 shipped' case).
    let rows = [(true, "shipped"), (true, "shipped")];
    let (shipped, ..) = count_work_brief_verdicts(&rows);
    assert_eq!(
        shipped, 0,
        "all-bookkeeping shipped input must yield 0 shipped in the tally"
    );
}

#[test]
fn bookkeeping_failed_not_counted_in_failed_tally() {
    let rows = [(true, "failed"), (false, "failed")];
    let (_, failed, _, _) = count_work_brief_verdicts(&rows);
    assert_eq!(
        failed, 1,
        "brf_idx_ failed must not inflate the failed count; got {failed}"
    );
}

#[test]
fn work_rows_counted_normally_when_no_bookkeeping() {
    let rows = [
        (false, "shipped"),
        (false, "failed"),
        (false, "submitted"),
        (false, "walking"),
    ];
    let (shipped, failed, walking, submitted) = count_work_brief_verdicts(&rows);
    assert_eq!(shipped, 1);
    assert_eq!(failed, 1);
    assert_eq!(submitted, 1);
    assert_eq!(walking, 1);
}
