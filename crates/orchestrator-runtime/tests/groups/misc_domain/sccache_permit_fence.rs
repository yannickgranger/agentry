use orchestrator_types::AgentRole;
use std::path::PathBuf;

#[test]
fn every_sccache_role_has_sccache_net_allow_in_permit_scope() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let seed_roles = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR")
        .join("seed/roles");

    assert!(
        seed_roles.exists(),
        "seed/roles dir not found at {}: failing loudly rather than skipping",
        seed_roles.display()
    );

    let entries = std::fs::read_dir(&seed_roles)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", seed_roles.display()));

    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".json") {
            continue;
        }

        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let role: AgentRole =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));

        if role.sccache {
            let has_permit = role
                .permit_scope
                .0
                .iter()
                .any(|s| s == "${SCCACHE_NET_ALLOW}");
            assert!(
                has_permit,
                "role '{}' ({}) has sccache:true but permit_scope does not contain \
                 \"${{SCCACHE_NET_ALLOW}}\" — sccache will crash without network access to \
                 the redis endpoint",
                role.name,
                path.display()
            );
        }
    }
}

/// #1673 / #1677 fence, post binary-cache retirement (RFC §5): a `sccache:true`
/// role compiles with `RUSTC_WRAPPER=sccache` against the `SCCACHE_REDIS_ENDPOINT`
/// the spawner injects, so its `sccache` MUST be the **redis-capable** build — the
/// apt `rust:1.96` sccache is `Redis: false` and silently falls back to a cold
/// container-local cache, so the fleet never reuses `agentry-sccache-redis`.
///
/// The redis-capable sccache used to be copied from `/host-binary-cache`; RFC §5
/// retires that recycling and **bakes** it into the `localhost/agentry-toolchain`
/// image-class (its `cargo install sccache` build is redis-capable — the bake's I2
/// smoke proves the binary). So the static guarantee is now: every `sccache:true`
/// role (except the alpine `sccache-probe` musl fixture, whose glibc sccache cannot
/// run there) MUST run the baked `localhost/agentry-toolchain` image. A `sccache:true`
/// role left on a plain `rust:1.96` base would regress to the non-redis apt build —
/// the exact #1673 symptom — so this fence pins the baked image.
#[test]
fn every_sccache_role_runs_the_redis_capable_baked_toolchain_image() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let seed_roles = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR")
        .join("seed/roles");

    assert!(
        seed_roles.exists(),
        "seed/roles dir not found at {}: failing loudly rather than skipping",
        seed_roles.display()
    );

    let entries = std::fs::read_dir(&seed_roles)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", seed_roles.display()));

    let mut checked = 0usize;
    for entry in entries {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".json") {
            continue;
        }

        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let role: AgentRole =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));

        // The alpine sccache-probe is a musl fixture — the glibc redis sccache cannot
        // run there, so it is exempt from the baked-toolchain requirement.
        if !role.sccache || role.image.name().contains("alpine") {
            continue;
        }

        assert_eq!(
            role.image.name(),
            "localhost/agentry-toolchain",
            "role '{}' ({}) has sccache:true but does not run the baked \
             localhost/agentry-toolchain image — it would fall back to the non-redis \
             apt sccache and never reuse agentry-sccache-redis (#1673 / #1677). The \
             redis-capable sccache is baked into the toolchain class (RFC §5), not \
             copied from the retired /host-binary-cache.",
            role.name,
            path.display(),
        );
        checked += 1;
    }

    assert!(
        checked >= 4,
        "expected at least 4 sccache:true roles on the baked toolchain image \
         (reviewer-mechanical, auditor, archaeologist, formatter) but only {checked} did \
         — the filter or seed files may have changed"
    );
}
