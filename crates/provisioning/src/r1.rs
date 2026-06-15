//! The R1 check runner — round-trip a redis instance via a [`RedisProbe`] and
//! label the verdict `R1`.

use crate::{ProvisionCheck, RedisProbe};

/// Run the R1 check against `endpoint` via `probe`: round-trip, classify the
/// observation, and label it `R1`. The whole rule lives in the engine so it is
/// one place, exercised by every `RedisProbe` implementation.
pub async fn run_r1(probe: &dyn RedisProbe, endpoint: &str) -> ProvisionCheck {
    let observed = probe.round_trip(endpoint).await;
    ProvisionCheck {
        id: "R1".to_string(),
        outcome: observed.classify(),
    }
}
