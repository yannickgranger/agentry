//! Serde round-trip sanity for the `MountSpec` value object, including the
//! deny_unknown_fields guard. See specs/concepts/provisioning.md.

use provisioning_model::MountSpec;

#[test]
fn round_trips_all_fields() {
    let m = MountSpec {
        source: "/host/path".to_string(),
        target: "/container/path".to_string(),
        readonly: true,
    };
    let json = serde_json::to_string(&m).expect("serialize");
    let back: MountSpec = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, m);
}

#[test]
fn readonly_defaults_to_false_when_absent() {
    let json = r#"{"source":"/host/path","target":"/container/path"}"#;
    let m: MountSpec = serde_json::from_str(json).expect("deserialize");
    assert_eq!(m.source, "/host/path");
    assert_eq!(m.target, "/container/path");
    assert!(!m.readonly);
}

#[test]
fn deny_unknown_fields_rejects_extra_key() {
    let json = r#"{"source":"/h","target":"/c","readonly":false,"extra":"x"}"#;
    assert!(serde_json::from_str::<MountSpec>(json).is_err());
}
