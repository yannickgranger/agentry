//! The R3 pairwise-distinct check — the pure model half of the "three SEPARATE
//! instances" rule. The behavioural cross-write half ([`CrossWriteResult`] + the
//! cross-write port) lives beside it; this confirms the trio is distinct in the
//! declared model before any I/O.

use crate::{CheckOutcome, ProvisionCheck};
use provisioning_model::RedisInstance;
use std::collections::HashSet;
use std::hash::Hash;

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
