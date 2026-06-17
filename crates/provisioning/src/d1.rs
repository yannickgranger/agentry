//! The D1 check runner — probe whether the daemon's single-instance lock is
//! acquirable via a [`LockProbe`] and label the verdict `D1`. A free lock means
//! no daemon holds it (the pre-launch coast is clear); a held lock is the #1866
//! double-daemon guard caught at verify, before a second daemon is launched.

use crate::{LockProbe, ProvisionCheck};

/// Run the D1 check against the daemon state directory `state_dir` via `probe`:
/// try to acquire the instance lock, classify what was observed, and label it
/// `D1`. The whole rule lives in the engine so it is one place, exercised by
/// every `LockProbe` implementation.
pub async fn run_d1_lock(probe: &dyn LockProbe, state_dir: &str) -> ProvisionCheck {
    ProvisionCheck {
        id: "D1".to_string(),
        outcome: probe.try_acquire(state_dir).await.classify(),
    }
}
