use orchestrator_types::{Event, EventKind};

#[test]
fn infra_blocker_event_roundtrips_via_eventkind() {
    let line =
        r#"{"at":"2026-06-04T00:00:00Z","type":"infra_blocker","detail":"redis 6380 unreachable"}"#;
    let e: Event = serde_json::from_str(line).expect("parse infra_blocker");
    match &e.kind {
        EventKind::InfraBlocker { detail } => {
            assert_eq!(detail, "redis 6380 unreachable");
        }
        other => panic!("expected EventKind::InfraBlocker, got {other:?}"),
    }
    assert!(!e.is_terminal());
    assert_eq!(e.verdict(), None);
    let serialised = serde_json::to_string(&e).expect("serialise");
    assert!(
        serialised.contains("\"type\":\"infra_blocker\""),
        "expected type=infra_blocker in: {serialised}"
    );
    assert!(
        serialised.contains("\"detail\":\"redis 6380 unreachable\""),
        "expected detail in: {serialised}"
    );
}
