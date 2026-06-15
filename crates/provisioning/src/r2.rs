//! The R2 check runner — read a redis instance's runtime policy via a
//! [`RedisProbe`], compare it against the declared [`RedisPolicy`], and label
//! the verdict `R2`.

use crate::{ProvisionCheck, RedisProbe};
use provisioning_model::RedisPolicy;

/// Run the R2 check against `endpoint` via `probe`: read the runtime policy,
/// evaluate it against `declared`, and label it `R2`. The whole rule lives in the
/// engine so it is one place, exercised by every `RedisProbe` implementation.
pub async fn run_r2(
    probe: &dyn RedisProbe,
    endpoint: &str,
    declared: &RedisPolicy,
) -> ProvisionCheck {
    let observed = probe.read_policy(endpoint).await;
    ProvisionCheck {
        id: "R2".to_string(),
        outcome: observed.evaluate(declared),
    }
}
