//! Serde round-trip sanity for the `SubstrateClass` enum (lowercase rename).
//! No `Default`: the substrate is selected from declared config, never defaulted.

use provisioning_model::SubstrateClass;

#[test]
fn serializes_to_lowercase_tag() {
    let json = serde_json::to_string(&SubstrateClass::Podman).expect("serialize");
    assert_eq!(json, "\"podman\"");
}

#[test]
fn deserializes_from_lowercase_tag() {
    let s: SubstrateClass = serde_json::from_str("\"podman\"").expect("deserialize");
    assert_eq!(s, SubstrateClass::Podman);
}

#[test]
fn round_trips_every_variant() {
    for (variant, json) in [
        (SubstrateClass::Podman, "\"podman\""),
        (SubstrateClass::Docker, "\"docker\""),
        (SubstrateClass::Lxc, "\"lxc\""),
        (SubstrateClass::Ssh, "\"ssh\""),
        (SubstrateClass::Vm, "\"vm\""),
    ] {
        let out = serde_json::to_string(&variant).expect("serialize");
        assert_eq!(out, json);
        let back: SubstrateClass = serde_json::from_str(json).expect("deserialize");
        assert_eq!(back, variant);
    }
}
