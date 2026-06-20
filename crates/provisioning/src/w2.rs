//! The W2 check runner — execute a member's declared [`ContainerProbe`] via a
//! [`ReadinessProbe`] and label the verdict `W2`.

use crate::{ProvisionCheck, ReadinessProbe};
use provisioning_model::ContainerProbe;

/// Run the W2 member-readiness check: execute the `declared` readiness probe
/// against the member at `target` via `probe`, classify the observation, and
/// label it `W2`. The `Http { path: /mcp }` form is the #2004 fix (a sidecar up
/// but MCP-dead). The whole rule lives in the engine so it is one place,
/// exercised by every `ReadinessProbe` impl.
pub async fn run_w2(
    probe: &dyn ReadinessProbe,
    target: &str,
    declared: &ContainerProbe,
) -> ProvisionCheck {
    let observed = probe.check(target, declared).await;
    ProvisionCheck {
        id: "W2".to_string(),
        outcome: observed.classify(),
    }
}
