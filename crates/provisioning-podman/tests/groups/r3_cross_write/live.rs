//! R3 cross-write isolation against real redis (Gate-4 reality). Gated on
//! `AGENTRY_TEST_REDIS_URL` and `#[ignore]`.
//!
//! Cross-instance isolation needs two endpoints, but the test may only touch the
//! test redis (6381 — never state/sccache). Two *logical databases* of the same
//! instance give both arms: a write to DB 0 is absent from DB 1 (separate
//! keyspaces → `Isolated`), while a write read back from the same DB is present
//! (→ `Leaked`). This proves the write / read / cleanup path and both verdicts
//! against real redis.
//!
//! Run with:
//! `AGENTRY_TEST_REDIS_URL=redis://127.0.0.1:6381 \
//!   cargo test -p provisioning-podman -- --ignored`

use provisioning::{run_r3, CheckOutcome, CrossWriteResult, RedisProbe};
use provisioning_podman::RedisRoundTripProbe;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn cross_write_detects_isolation_and_sharing_on_live_redis() {
    let Some(base) = test_redis_url() else { return };
    let probe = RedisRoundTripProbe;

    // Distinct logical DBs on the same instance → separate keyspaces → Isolated.
    let db0 = format!("{base}/0");
    let db1 = format!("{base}/1");
    let isolated = probe.cross_write(&db0, &db1).await;
    assert_eq!(
        isolated,
        CrossWriteResult::Isolated,
        "DB0 and DB1 are separate keyspaces"
    );
    let pass = run_r3(&probe, &db0, &db1).await;
    assert_eq!(pass.id, "R3");
    assert_eq!(pass.outcome, CheckOutcome::Pass);

    // Same instance + same DB → the sentinel is read straight back → Leaked.
    let leaked = probe.cross_write(&db0, &db0).await;
    assert!(
        matches!(leaked, CrossWriteResult::Leaked { .. }),
        "a write read back from the same store must leak, got {leaked:?}"
    );
    let fail = run_r3(&probe, &db0, &db0).await;
    assert_eq!(fail.id, "R3");
    assert!(matches!(fail.outcome, CheckOutcome::Fail { .. }));
}
