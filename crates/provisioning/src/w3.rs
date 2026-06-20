//! The W3 check runner — intra-unit wiring: resolve a member's name on the
//! unit's shared network via a [`NetworkProbe`] and label the verdict `W3`.

use crate::{NetworkProbe, ProvisionCheck};

/// Run the W3 intra-unit-wiring check: resolve `member` on `network` via `probe`,
/// classify the observation, and label it `W3`. **Reuses the `NetworkProbe`
/// port** — "members reach each other on the shared network" is the same
/// DNS-resolution observation `run_n1` makes for the substrate; only the check
/// label differs, so no new probe port is introduced.
pub async fn run_w3(probe: &dyn NetworkProbe, network: &str, member: &str) -> ProvisionCheck {
    let observed = probe.resolve(network, member).await;
    ProvisionCheck {
        id: "W3".to_string(),
        outcome: observed.classify(),
    }
}
