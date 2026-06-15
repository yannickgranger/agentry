//! The M1 check runner — probe meili's `/health` via a [`MeiliProbe`] and label
//! the verdict `M1`.

use crate::{MeiliProbe, ProvisionCheck};

/// Run the M1 meili-health check: `GET {url}/health` via `probe`, classify the
/// observation, and label it `M1`. The whole rule lives in the engine so it is
/// one place, exercised by every `MeiliProbe` implementation.
pub async fn run_m1(probe: &dyn MeiliProbe, url: &str) -> ProvisionCheck {
    let observed = probe.health(url).await;
    ProvisionCheck {
        id: "M1".to_string(),
        outcome: observed.classify(),
    }
}
