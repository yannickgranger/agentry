//! Serde round-trip sanity for the `SubstrateClass` enum (lowercase rename).
//! See specs/concepts/provisioning.md.

use provisioning_model::SubstrateClass;

#[test]
fn podman_serialises_to_lowercase() {
    let json = serde_json::to_string(&SubstrateClass::Podman).expect("serialize");
    assert_eq!(json, "\"podman\"");
}

#[test]
fn podman_deserialises_from_lowercase() {
    let s: SubstrateClass = serde_json::from_str("\"podman\"").expect("deserialize");
    assert_eq!(s, SubstrateClass::Podman);
}

#[test]
fn all_variants_round_trip_lowercase() {
    for (variant, expected) in [
        (SubstrateClass::Podman, "\"podman\""),
        (SubstrateClass::Docker, "\"docker\""),
        (SubstrateClass::Lxc, "\"lxc\""),
        (SubstrateClass::Ssh, "\"ssh\""),
        (SubstrateClass::Vm, "\"vm\""),
    ] {
        let json = serde_json::to_string(&variant).expect("serialize");
        assert_eq!(json, expected);
        let back: SubstrateClass = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, variant);
    }
}

#[test]
fn default_is_podman() {
    assert_eq!(SubstrateClass::default(), SubstrateClass::Podman);
}
