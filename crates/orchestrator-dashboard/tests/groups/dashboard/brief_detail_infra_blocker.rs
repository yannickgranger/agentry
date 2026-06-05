//! Net-new behavior-anchor test for the infra_blocker panel in brief_detail.
//! Infra-free: brief_detail is pure format! with no State or Redis dependency.

use axum::extract::Path;
use orchestrator_dashboard::routes::views::brief_detail;

#[tokio::test]
async fn brief_detail_renders_infra_blocker_panel_and_pill() {
    let html = brief_detail(Path("brf_test_ib".to_string())).await;
    let body = html.0;
    assert!(
        body.contains(r#"id="infra-blockers""#),
        "brief_detail must render the infra-blockers panel element"
    );
    assert!(
        body.contains("bg-amber-900"),
        "brief_detail must render infra_blocker with amber pill style"
    );
    assert!(
        body.contains("e.detail"),
        "brief_detail must render the infra_blocker event's detail field"
    );
}
