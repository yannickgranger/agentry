//! The U1 check runner — read a role-runner binary's embedded build provenance
//! via a [`RunnerProbe`] and label the verdict `U1`, comparing the runner's SHA
//! against the deploy `basis`.

use crate::{ProvisionCheck, RunnerProbe};

/// Run the U1 check against the runner binary at `runner` via `probe`: read its
/// `--version` provenance, evaluate the embedded SHA against the deploy `basis`,
/// and label it `U1`. The whole rule lives in the engine so it is one place,
/// exercised by every `RunnerProbe` implementation.
pub async fn run_u1(probe: &dyn RunnerProbe, runner: &str, basis: &str) -> ProvisionCheck {
    let observed = probe.provenance(runner).await;
    ProvisionCheck {
        id: "U1".to_string(),
        outcome: observed.evaluate(basis),
    }
}
