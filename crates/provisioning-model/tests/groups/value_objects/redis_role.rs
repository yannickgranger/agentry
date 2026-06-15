//! Serde round-trip sanity for the `RedisRole` enum (lowercase rename).
//! See specs/concepts/provisioning.md.

use provisioning_model::RedisRole;

#[test]
fn all_variants_round_trip_lowercase() {
    for (variant, expected) in [
        (RedisRole::State, "\"state\""),
        (RedisRole::Sccache, "\"sccache\""),
        (RedisRole::Test, "\"test\""),
    ] {
        let json = serde_json::to_string(&variant).expect("serialize");
        assert_eq!(json, expected);
        let back: RedisRole = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, variant);
    }
}
