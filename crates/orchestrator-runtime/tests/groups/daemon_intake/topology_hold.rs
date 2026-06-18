//! Behavior test for the per-project topology-apply admission hold
//! (`brief_sequencer::park_if_topology_held`).
//!
//! Exercises the gate end-to-end against live test-redis: a brief whose project
//! has a `PendingTopologyApply` marker is parked (returns `true`, lands on the
//! parked list); a brief for an unheld project — or with no project — is
//! admitted (returns `false`, nothing parked). The wiring into
//! `process_next_brief` (early return on park) is a structural property of that
//! function, verified by reading the source — matching the `sequencer_hold`
//! treatment of `poll_redeploy_hold`.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL`, stays `#[ignore]` so the
//! workspace-wide `cargo test` pass stays green without a Redis dependency.

use orchestrator_infra::redis_io::{
    clear_pending_topology_apply, clear_topology_parked, connect, read_topology_parked,
    write_pending_topology_apply,
};
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::brief_sequencer::park_if_topology_held;
use orchestrator_types::{now, Brief, Payload, PendingTopologyApply, ProjectSlug, VersionedRef};

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn brief_for(project: &str) -> Brief {
    let payload: Payload = serde_json::json!({ "issue_title": "topology-hold test" });
    Brief::new("test-session", VersionedRef::new("topo", 1), payload).with_project(project)
}

fn marker_for(project: &str) -> PendingTopologyApply {
    PendingTopologyApply {
        project: ProjectSlug(project.to_string()),
        requesting_session: "captain-cli".to_string(),
        requested_at: now(),
        quiesced_at: None,
    }
}

/// Held project: the brief is parked (returns true) and lands on the list.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn held_project_parks_the_brief() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let p = ProjectSlug("topohold-held".to_string());
    clear_pending_topology_apply(&mut conn, &p).await.ok();
    clear_topology_parked(&mut conn, &p).await.ok();

    write_pending_topology_apply(&mut conn, &marker_for("topohold-held"))
        .await
        .expect("set marker");

    let brief = brief_for("topohold-held");
    let parked = park_if_topology_held(&mut conn, &brief).await;
    assert!(
        parked,
        "a held project's brief must be parked (return true)"
    );

    let list = read_topology_parked(&mut conn, &p)
        .await
        .expect("read parked");
    assert_eq!(
        list.len(),
        1,
        "the parked brief must be on the project's list"
    );
    assert_eq!(
        list[0].id, brief.id,
        "the parked brief must be the one held"
    );

    clear_pending_topology_apply(&mut conn, &p).await.ok();
    clear_topology_parked(&mut conn, &p).await.ok();
}

/// Unheld project: the brief is admitted (returns false) and nothing is parked.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn unheld_project_admits_the_brief() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let p = ProjectSlug("topohold-unheld".to_string());
    clear_pending_topology_apply(&mut conn, &p).await.ok();
    clear_topology_parked(&mut conn, &p).await.ok();

    let brief = brief_for("topohold-unheld");
    let parked = park_if_topology_held(&mut conn, &brief).await;
    assert!(
        !parked,
        "an unheld project's brief must be admitted (return false)"
    );

    let list = read_topology_parked(&mut conn, &p)
        .await
        .expect("read parked");
    assert!(
        list.is_empty(),
        "nothing must be parked for an unheld project"
    );
}

/// Project-less brief: admitted (returns false), no redis touched.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn project_less_brief_is_admitted() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let payload: Payload = serde_json::json!({ "issue_title": "no project" });
    let brief = Brief::new("test-session", VersionedRef::new("topo", 1), payload);
    let parked = park_if_topology_held(&mut conn, &brief).await;
    assert!(
        !parked,
        "a brief with no project can never be held — must be admitted"
    );
}
