//! `RedisMarkerProbe` GET + parse against real redis (Gate-4 reality). Gated on
//! `AGENTRY_TEST_REDIS_URL` and `#[ignore]` so the workspace-wide `cargo test`
//! compiles it but never runs it without a live redis dependency. Writes the
//! marker to the *test* redis (no daemon reads the test-redis marker) and cleans
//! up after.
//!
//! Run with:
//! `AGENTRY_TEST_REDIS_URL=redis://127.0.0.1:6381 \
//!   cargo test -p provisioning-podman --test d1_marker -- --ignored`

use orchestrator_types::{BuildProvenance, MARKER_KEY};
use provisioning::{run_d1_marker, CheckOutcome, MarkerProbe, MarkerProbeResult};
use provisioning_podman::RedisMarkerProbe;
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// A daemon marker written to the live test redis reads back as `Observed`, and
/// `run_d1_marker` passes at the matching basis and fails at a stale one.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn reads_daemon_marker_from_live_redis() {
    let Some(url) = test_redis_url() else { return };

    // Stand in for a started daemon: write a BuildProvenance marker.
    let prov = BuildProvenance {
        sha: "abc123".to_string(),
        built_at: "2026".to_string(),
        version: "0.1.0".to_string(),
    };
    let client = redis::Client::open(url.clone()).expect("open redis client");
    let mut conn = client
        .get_multiplexed_async_connection()
        .await
        .expect("connect to test redis");
    let json = serde_json::to_string(&prov).expect("serialize marker");
    let _: () = conn.set(MARKER_KEY, &json).await.expect("set marker");

    let observed = RedisMarkerProbe.marker(&url).await;
    assert_eq!(
        observed,
        MarkerProbeResult::Observed {
            sha: "abc123".to_string()
        }
    );

    let check = run_d1_marker(&RedisMarkerProbe, &url, "abc123").await;
    assert_eq!(check.id, "D1");
    assert_eq!(check.outcome, CheckOutcome::Pass);

    let stale = run_d1_marker(&RedisMarkerProbe, &url, "differentsha").await;
    assert!(matches!(stale.outcome, CheckOutcome::Fail { .. }));

    let _: redis::RedisResult<()> = conn.del(MARKER_KEY).await;
}

/// With no marker written, the probe observes `Absent` and D1 fails.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn absent_marker_against_live_redis() {
    let Some(url) = test_redis_url() else { return };

    let client = redis::Client::open(url.clone()).expect("open redis client");
    let mut conn = client
        .get_multiplexed_async_connection()
        .await
        .expect("connect to test redis");
    let _: redis::RedisResult<()> = conn.del(MARKER_KEY).await;

    assert_eq!(
        RedisMarkerProbe.marker(&url).await,
        MarkerProbeResult::Absent
    );

    let check = run_d1_marker(&RedisMarkerProbe, &url, "anysha").await;
    assert_eq!(check.id, "D1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
