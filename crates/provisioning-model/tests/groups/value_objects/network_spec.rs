//! Serde round-trip sanity for the `NetworkSpec` value object.
//! See specs/concepts/provisioning.md.

use provisioning_model::NetworkSpec;

#[test]
fn round_trips() {
    let n = NetworkSpec {
        name: "agentry-net".to_string(),
    };
    let json = serde_json::to_string(&n).expect("serialize");
    let back: NetworkSpec = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, n);
}

#[test]
fn deny_unknown_fields_rejects_extra_key() {
    let json = r#"{"name":"agentry-net","driver":"bridge"}"#;
    assert!(serde_json::from_str::<NetworkSpec>(json).is_err());
}
