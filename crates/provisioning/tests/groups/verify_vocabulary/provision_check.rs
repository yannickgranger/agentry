//! Serde round-trip sanity for the `ProvisionCheck` value object.
//! See specs/concepts/provisioning.md.

use provisioning::{CheckOutcome, ProvisionCheck};

#[test]
fn round_trips() {
    let c = ProvisionCheck {
        id: "R1".to_string(),
        outcome: CheckOutcome::Pass,
    };
    let json = serde_json::to_string(&c).expect("serialize");
    let back: ProvisionCheck = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, c);
}

#[test]
fn deny_unknown_fields_rejects_extra_key() {
    let json = r#"{"id":"R1","outcome":"Pass","extra":1}"#;
    assert!(serde_json::from_str::<ProvisionCheck>(json).is_err());
}
