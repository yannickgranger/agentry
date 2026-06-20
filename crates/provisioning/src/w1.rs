//! The W1 check runner — observe a declared workspace volume's population via a
//! [`VolumeProbe`] and label the verdict `W1`.

use crate::{ProvisionCheck, VolumeProbe};

/// Run the W1 volume-population check: observe the workspace volume at `location`
/// via `probe`, compare the observed git HEAD against the declared `expected_sha`,
/// and label it `W1`. The whole rule lives in the engine so it is one place,
/// exercised by every `VolumeProbe` impl. A `Batch` that declares no workspace
/// volume (a `VolumeSource::Empty` probe-only role) runs no W1 check — the
/// composer skips it; `Unpopulated` is the boot blocker, not a missing workspace.
pub async fn run_w1(probe: &dyn VolumeProbe, location: &str, expected_sha: &str) -> ProvisionCheck {
    let observed = probe.population(location).await;
    ProvisionCheck {
        id: "W1".to_string(),
        outcome: observed.evaluate(expected_sha),
    }
}
