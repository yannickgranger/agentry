//! The R3 checks — the executable "three SEPARATE instances" rule. The pure model
//! half ([`run_r3_distinct`]) confirms the trio is pairwise-distinct in the
//! declared model before any I/O; the behavioural half ([`run_r3`]) cross-writes
//! a sentinel between two instances via a [`RedisProbe`] and classifies whether it
//! leaked.

use crate::{CheckOutcome, ProvisionCheck, RedisProbe};
use provisioning_model::RedisInstance;
use std::collections::HashSet;
use std::hash::Hash;

/// Run the R3 cross-write isolation check between `writer_endpoint` and
/// `reader_endpoint` via `probe`: write a sentinel to one, look for it in the
/// other, classify the observation, and label it `R3`. The rule lives in the
/// engine so it is one place, exercised by every `RedisProbe` implementation.
pub async fn run_r3(
    probe: &dyn RedisProbe,
    writer_endpoint: &str,
    reader_endpoint: &str,
) -> ProvisionCheck {
    let observed = probe.cross_write(writer_endpoint, reader_endpoint).await;
    ProvisionCheck {
        id: "R3".to_string(),
        outcome: observed.classify(),
    }
}

/// Check that `instances` are pairwise-distinct — distinct roles, names, and
/// published host ports — and label the verdict `R3:distinct`. A pure model check
/// (no I/O): it catches a malformed manifest declaring two instances as one,
/// before the behavioural cross-write check probes the live substrate.
#[must_use]
pub fn run_r3_distinct(instances: &[RedisInstance]) -> ProvisionCheck {
    ProvisionCheck {
        id: "R3:distinct".to_string(),
        outcome: check_distinct(instances),
    }
}

/// `Pass` when the trio's roles, names, and published ports are each
/// collision-free; otherwise `Fail` naming every dimension that collides.
fn check_distinct(instances: &[RedisInstance]) -> CheckOutcome {
    let mut collisions = Vec::new();
    if !all_unique(instances.iter().map(|i| i.role)) {
        collisions.push("duplicate role");
    }
    if !all_unique(instances.iter().map(|i| i.name.as_str())) {
        collisions.push("duplicate name");
    }
    if !all_unique(instances.iter().filter_map(|i| i.host_port)) {
        collisions.push("duplicate host_port");
    }
    if collisions.is_empty() {
        CheckOutcome::Pass
    } else {
        CheckOutcome::Fail {
            expected: "pairwise-distinct redis instances".to_string(),
            actual: collisions.join("; "),
        }
    }
}

/// Whether every item the iterator yields is unique.
fn all_unique<T: Eq + Hash>(mut iter: impl Iterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    iter.all(|item| seen.insert(item))
}
