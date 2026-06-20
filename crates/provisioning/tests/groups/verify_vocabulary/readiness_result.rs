//! `ReadinessResult::classify()` — the W2 observation→verdict mapping (#2004).
//! See specs/concepts/provisioning.md.

use provisioning::{CheckOutcome, ReadinessResult};

#[test]
fn ready_passes() {
    assert_eq!(ReadinessResult::Ready.classify(), CheckOutcome::Pass);
}

#[test]
fn unready_fails_carrying_the_cause() {
    let r = ReadinessResult::Unready {
        detail: "mcp endpoint returned 503".to_string(),
    };
    match r.classify() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("503")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn unreachable_fails_carrying_the_cause() {
    let r = ReadinessResult::Unreachable {
        detail: "connection refused".to_string(),
    };
    match r.classify() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("connection refused")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn round_trips() {
    let r = ReadinessResult::Unready {
        detail: "up but MCP-dead".to_string(),
    };
    let json = serde_json::to_string(&r).expect("serialize");
    let back: ReadinessResult = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, r);
}
