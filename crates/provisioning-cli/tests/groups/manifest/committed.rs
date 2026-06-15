//! The committed `provisioning/agentry.substrate.json` manifest is hand-authored
//! against `deny_unknown_fields`; this guards it against a typo'd key, a wrong
//! `RedisRole` case, or a type drift shipping silently and only surfacing when an
//! operator runs `provisioning verify`. The `include_str!` path is itself
//! compile-checked — the manifest must exist where the CLI expects it.

use provisioning_model::{RedisRole, SubstrateSpec};

const MANIFEST: &str = include_str!("../../../../../provisioning/agentry.substrate.json");

#[test]
fn committed_manifest_deserializes_into_a_substrate_spec() {
    let spec: SubstrateSpec = match serde_json::from_str(MANIFEST) {
        Ok(spec) => spec,
        Err(err) => panic!("committed manifest must deserialize: {err}"),
    };

    // The redis trio is exactly three, one per role — the shape R3 enforces.
    assert_eq!(spec.redis.len(), 3, "the manifest declares the redis trio");
    let mut roles: Vec<RedisRole> = spec.redis.iter().map(|r| r.role).collect();
    roles.sort_by_key(|r| format!("{r:?}"));
    roles.dedup();
    assert_eq!(roles.len(), 3, "the three roles are pairwise-distinct");

    // The sccache instance is DNS-only (no host port) — the host-side Degraded
    // case the battery's aggregate relies on.
    let sccache = spec
        .redis
        .iter()
        .find(|r| r.role == RedisRole::Sccache)
        .expect("the trio includes the sccache instance");
    assert_eq!(sccache.host_port, None, "sccache is DNS-only");

    // sccache backs the compile cache and the network is the shared one.
    assert_eq!(spec.sccache.redis_instance, RedisRole::Sccache);
    assert_eq!(spec.network.name, "agentry-net");
}
