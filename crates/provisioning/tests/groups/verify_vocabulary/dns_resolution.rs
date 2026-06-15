//! N1's classification rule: `DnsResolution::classify()` -> `CheckOutcome`.
//! See specs/concepts/provisioning.md ## DnsResolution.

use provisioning::{CheckOutcome, DnsResolution};

#[test]
fn resolved_classifies_as_pass() {
    let r = DnsResolution::Resolved {
        address: "10.89.13.4".to_string(),
    };
    assert_eq!(r.classify(), CheckOutcome::Pass);
}

#[test]
fn unresolved_classifies_as_fail_carrying_the_detail() {
    let r = DnsResolution::Unresolved {
        detail: "getent exited 2".to_string(),
    };
    match r.classify() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("getent")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn network_missing_classifies_as_fail_carrying_the_detail() {
    let r = DnsResolution::NetworkMissing {
        detail: "agentry-net not found".to_string(),
    };
    match r.classify() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("agentry-net")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn round_trips_serde() {
    for r in [
        DnsResolution::Resolved {
            address: "10.0.0.1".to_string(),
        },
        DnsResolution::Unresolved {
            detail: "x".to_string(),
        },
        DnsResolution::NetworkMissing {
            detail: "y".to_string(),
        },
    ] {
        let json = serde_json::to_string(&r).expect("serialize");
        let back: DnsResolution = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, r);
    }
}
