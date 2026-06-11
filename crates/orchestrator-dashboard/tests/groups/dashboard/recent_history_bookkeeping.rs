//! Regression tests for the bookkeeping-brief segregation in the dashboard
//! history view (issue #1775).
//!
//! Drives the live `/` route through `tower::ServiceExt::oneshot` against a
//! real `DashboardStore`. Gated on `AGENTRY_TEST_REDIS_URL` so the
//! workspace-wide `cargo test` pass stays green without a Redis dependency.
//!
//! Coverage:
//! - A `brf_idx_*` brief carries the "bookkeeping" badge in the rendered HTML
//!   (visually distinct from work briefs, with muted opacity).
//! - A shipped work brief renders with the "shipped" emerald badge — not the
//!   bookkeeping badge — confirming the predicate selects only `brf_idx_*` ids.
//!
//! The count-tally exclusion (`!r.bookkeeping && r.kind == "shipped"`) is not
//! asserted here because the scan reads ALL briefs in the test Redis instance,
//! making the exact tally non-deterministic. That invariant is covered by
//! `BriefId::is_bookkeeping()` tests in `orchestrator-types` (the predicate
//! that drives the `bookkeeping` field on every `RecentBriefRow`).

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use orchestrator_dashboard::routes::views;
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
