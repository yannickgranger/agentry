//! Pure gate fan-in decision — folds a multiset of role verdicts against a
//! `GatePolicy` into a `Decide`. Moved verbatim from
//! `orchestrator_types::lifecycle` (audit cluster 2); the `Decide` /
//! `GateConfig` / `GatePolicy` types stay there.

use orchestrator_types::lifecycle::{Decide, GateConfig, GatePolicy};
use orchestrator_types::EventVerdict;
use std::collections::BTreeMap;

/// Pure gate-fan-in decision. Folds the multiset of role-name → verdict
/// reports collected so far against the gate's policy and expected role
/// list. No I/O, no async, no allocation beyond the returned `Decide`
/// value (the `detail` strings).
///
/// `received` keys are full role names (`NodeId.0` values);
/// values are the verdict that role reported. `gate.expected_roles`
/// enumerates which role names must appear in `received` for the gate
/// to be satisfied.
#[must_use]
pub fn decide(received: &BTreeMap<String, EventVerdict>, gate: &GateConfig) -> Decide {
    match &gate.policy {
        GatePolicy::AllMustPass => decide_all_must_pass(received, &gate.expected_roles),
        GatePolicy::FailFast => decide_fail_fast(received, &gate.expected_roles),
        GatePolicy::Majority { threshold_pct } => {
            decide_majority(received, &gate.expected_roles, *threshold_pct)
        }
    }
}

/// First-pass scan: returns the first hard-rejection verdict (Rejected or
/// Escalated) found among `received`, or `None` if none present.
fn check_hard_failures(received: &BTreeMap<String, EventVerdict>) -> Option<Decide> {
    for (role, verdict) in received {
        if matches!(verdict, EventVerdict::Rejected) {
            return Some(Decide::Reject {
                detail: format!("verifier {role} rejected"),
            });
        }
        if matches!(verdict, EventVerdict::Escalated) {
            return Some(Decide::Reject {
                detail: format!("verifier {role} escalated"),
            });
        }
    }
    None
}

/// Second-pass scan: returns the first soft-failure verdict (Failed or
/// ReworkNeeded) found among `received`, or `None` if none present.
fn check_soft_failures(received: &BTreeMap<String, EventVerdict>) -> Option<Decide> {
    for (role, verdict) in received {
        if matches!(verdict, EventVerdict::Failed) {
            return Some(Decide::Rework {
                detail: format!("verifier {role} failed"),
            });
        }
        if matches!(verdict, EventVerdict::ReworkNeeded) {
            return Some(Decide::Rework {
                detail: format!("verifier {role} requested rework"),
            });
        }
    }
    None
}

fn decide_all_must_pass(received: &BTreeMap<String, EventVerdict>, expected: &[String]) -> Decide {
    if let Some(d) = check_hard_failures(received) {
        return d;
    }
    if let Some(d) = check_soft_failures(received) {
        return d;
    }
    if expected.iter().all(|r| {
        received
            .get(r)
            .is_some_and(|v| matches!(v, EventVerdict::Shipped))
    }) {
        Decide::Pass
    } else {
        Decide::Wait
    }
}

fn decide_fail_fast(received: &BTreeMap<String, EventVerdict>, expected: &[String]) -> Decide {
    for (role, verdict) in received {
        match verdict {
            EventVerdict::Rejected => {
                return Decide::Reject {
                    detail: format!("verifier {role} rejected"),
                };
            }
            EventVerdict::Escalated => {
                return Decide::Reject {
                    detail: format!("verifier {role} escalated"),
                };
            }
            EventVerdict::Failed => {
                return Decide::Rework {
                    detail: format!("verifier {role} failed"),
                };
            }
            EventVerdict::ReworkNeeded => {
                return Decide::Rework {
                    detail: format!("verifier {role} requested rework"),
                };
            }
            EventVerdict::Shipped => {}
        }
    }
    if expected.iter().all(|r| {
        received
            .get(r)
            .is_some_and(|v| matches!(v, EventVerdict::Shipped))
    }) {
        Decide::Pass
    } else {
        Decide::Wait
    }
}

fn decide_majority(
    received: &BTreeMap<String, EventVerdict>,
    expected: &[String],
    threshold_pct: u32,
) -> Decide {
    let n: u32 = u32::try_from(expected.len()).unwrap_or(u32::MAX);
    let mut s: u32 = 0;
    let mut soft_fail: u32 = 0;
    let mut hard_fail: u32 = 0;
    for verdict in received.values() {
        match verdict {
            EventVerdict::Shipped => s += 1,
            EventVerdict::Failed | EventVerdict::ReworkNeeded => soft_fail += 1,
            EventVerdict::Rejected | EventVerdict::Escalated => hard_fail += 1,
        }
    }

    if hard_fail > 0 {
        return Decide::Reject {
            detail: format!("majority gate hard fail count {hard_fail}"),
        };
    }

    let threshold_total = u64::from(threshold_pct) * u64::from(n);
    if u64::from(s) * 100 >= threshold_total {
        return Decide::Pass;
    }

    let received_count: u32 = u32::try_from(received.len()).unwrap_or(u32::MAX);
    let unreported = n.saturating_sub(received_count);
    let max_possible = unreported.saturating_add(s);
    let all_reported = s.saturating_add(soft_fail) == n;

    if all_reported && soft_fail > 0 {
        return Decide::Rework {
            detail: format!("majority threshold {threshold_pct} not reached, soft fails present"),
        };
    }

    if u64::from(max_possible) * 100 < threshold_total {
        return Decide::Reject {
            detail: format!("majority threshold {threshold_pct} unreachable"),
        };
    }

    Decide::Wait
}
