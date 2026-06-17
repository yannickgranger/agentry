//! The D1 check runners — both halves of the §9 single-daemon guard, each
//! labelling the verdict `D1`. [`run_d1_lock`] is the **pre-launch** half: probe
//! whether the instance lock is acquirable via a [`LockProbe`] — a free lock
//! means no daemon holds it, a held lock is the #1866 double-daemon caught before
//! a second daemon is launched. [`run_d1_marker`] is the **post-boot** half:
//! read the running daemon's build-provenance marker via a [`MarkerProbe`] and
//! compare its embedded SHA against the deploy `basis` — a mismatch means the
//! live daemon is not the build the redeploy just staged.

use crate::{LockProbe, MarkerProbe, ProvisionCheck};

/// Run the D1 pre-launch check against the daemon state directory `state_dir` via
/// `probe`: try to acquire the instance lock, classify what was observed, and
/// label it `D1`. The whole rule lives in the engine so it is one place,
/// exercised by every `LockProbe` implementation.
pub async fn run_d1_lock(probe: &dyn LockProbe, state_dir: &str) -> ProvisionCheck {
    ProvisionCheck {
        id: "D1".to_string(),
        outcome: probe.try_acquire(state_dir).await.classify(),
    }
}

/// Run the D1 post-boot check against the running daemon's build-provenance
/// marker via `probe`: read the marker from `endpoint`, evaluate its embedded SHA
/// against the deploy `basis`, and label it `D1`. The whole rule lives in the
/// engine so it is one place, exercised by every `MarkerProbe` implementation.
pub async fn run_d1_marker(probe: &dyn MarkerProbe, endpoint: &str, basis: &str) -> ProvisionCheck {
    ProvisionCheck {
        id: "D1".to_string(),
        outcome: probe.marker(endpoint).await.evaluate(basis),
    }
}
