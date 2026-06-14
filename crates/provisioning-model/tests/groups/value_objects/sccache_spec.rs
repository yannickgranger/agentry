//! Serde round-trip sanity for the `SccacheSpec` value object.
//! See specs/concepts/provisioning.md.

use provisioning_model::{RedisRole, SccacheSpec};

#[test]
fn round_trips_pointing_at_the_sccache_instance() {
    let s = SccacheSpec {
        enabled: true,
        key_prefix: "agentry".to_string(),
        redis_instance: RedisRole::Sccache,
    };
    let json = serde_json::to_string(&s).expect("serialize");
    let back: SccacheSpec = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, s);
    assert_eq!(back.redis_instance, RedisRole::Sccache);
}
