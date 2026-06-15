//! The N1 check runner — resolve a container name on a podman network via a
//! [`NetworkProbe`] and label the verdict `N1`.

use crate::{NetworkProbe, ProvisionCheck};

/// Run the N1 inter-container DNS check: resolve `target` on `network` via
/// `probe`, classify the observation, and label it `N1`. The whole rule lives in
/// the engine so it is one place, exercised by every `NetworkProbe` impl.
pub async fn run_n1(probe: &dyn NetworkProbe, network: &str, target: &str) -> ProvisionCheck {
    let observed = probe.resolve(network, target).await;
    ProvisionCheck {
        id: "N1".to_string(),
        outcome: observed.classify(),
    }
}
