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

#[test]
fn prebaked_classes_bake_jq() {
    // Both production image-classes host `prebaked` roles (zero-spawn-install,
    // RFC §5): `localhost/agentry-agent` (the coder) and `localhost/agentry-toolchain`
    // (formatter / auditor / reviewer-mechanical / archaeologist). A prebaked role
    // skips the spawn-time package install entirely, so every tool it uses must be
    // baked — `jq` was the last baseline gap (`bash`/`coreutils` come from the base,
    // `ca-certificates` was already baked). `jq` MUST therefore be one of each
    // class's baked `packages`. This fence keeps a future edit from silently dropping
    // jq and re-coupling a prebaked role to a spawn-time install (the manifest-side
    // mirror of the role-side `prebaked_image_baked` fence in orchestrator-runtime).
    let spec: SubstrateSpec =
        serde_json::from_str(MANIFEST).expect("committed manifest must deserialize");

    for class in ["localhost/agentry-agent", "localhost/agentry-toolchain"] {
        let image = spec
            .images
            .iter()
            .find(|i| i.produces.name() == class)
            .unwrap_or_else(|| panic!("the manifest declares the {class} class"));

        assert!(
            image.packages.iter().any(|p| p == "jq"),
            "the prebaked class {class} must bake jq; baked packages: {:?}",
            image.packages
        );
    }
}
