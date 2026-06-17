//! The D1 runner: `run_d1_lock` probes the instance lock via a `LockProbe`,
//! classifies what was observed, and labels the verdict `D1`. Exercised here
//! with a fixed (fake) probe, no real flock.
//! See specs/concepts/provisioning.md ## LockProbe.

use async_trait::async_trait;
use provisioning::{run_d1_lock, CheckOutcome, LockProbe, LockProbeResult};

struct FixedLock(LockProbeResult);

#[async_trait]
impl LockProbe for FixedLock {
    async fn try_acquire(&self, _state_dir: &str) -> LockProbeResult {
        self.0.clone()
    }
}

#[tokio::test]
async fn free_lock_yields_d1_pass() {
    let probe = FixedLock(LockProbeResult::Free);
    let check = run_d1_lock(&probe, "/ignored/state").await;
    assert_eq!(check.id, "D1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn held_lock_yields_d1_fail_naming_the_holder() {
    let probe = FixedLock(LockProbeResult::Held { holder: Some(4242) });
    let check = run_d1_lock(&probe, "/ignored/state").await;
    assert_eq!(check.id, "D1");
    match check.outcome {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("4242")),
        other => panic!("expected Fail, got {other:?}"),
    }
}
