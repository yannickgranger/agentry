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

/// #1673 fence: `reviewer-mechanical` compiles the workspace via cargo with
/// `RUSTC_WRAPPER=sccache`, but the `rust:1.93` image's apt `sccache` is built
/// WITHOUT the redis backend (`Redis: false`) — it silently ignores the
/// `SCCACHE_REDIS_ENDPOINT` the spawner injects and caches to a cold,
/// container-local dir, so the fleet never reused `agentry-sccache-redis` and
/// every reviewer-mechanical compile paid the full closure cold. The role MUST
/// install the redis-capable host `sccache` from `/host-binary-cache` so it
/// shadows the apt build (`/usr/local/bin` precedes `/usr/bin` on PATH).
/// Removing that line regresses every reviewer-mechanical compile to a cold
/// cache — the exact #1673 symptom — so this fence pins it.
#[test]
fn reviewer_mechanical_installs_redis_capable_sccache_from_host_cache() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR")
        .join("seed/roles/reviewer-mechanical-agentry-v1.json");

    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let role: AgentRole =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));

    assert!(
        role.sccache,
        "reviewer-mechanical-agentry must keep sccache:true (the redis env injection \
         depends on it)"
    );
    let installs_redis_sccache = role
        .extra_bootstrap
        .iter()
        .any(|c| c.contains("/host-binary-cache/sccache") && c.contains("/usr/local/bin/sccache"));
    assert!(
        installs_redis_sccache,
        "reviewer-mechanical-agentry extra_bootstrap MUST install the redis-capable \
         sccache from /host-binary-cache to /usr/local/bin — the apt sccache has no \
         redis backend (#1673). extra_bootstrap was: {:?}",
        role.extra_bootstrap
    );
}

/// #1677 fence: every sccache:true role on the rust:1.93 image that mounts
/// /host-binary-cache MUST install the redis-capable sccache from it, shadowing
/// the apt build on PATH. The apt rust:1.93 sccache is built WITHOUT the redis
/// backend (Redis: false) — it silently ignores SCCACHE_REDIS_ENDPOINT and
/// falls back to a cold container-local cache. Roles currently covered:
/// reviewer-mechanical-agentry, archaeologist-claude-agentry, auditor-claude-agentry.
/// sccache-probe is excluded — it is alpine/musl, the host glibc binary cannot run there.
#[test]
fn every_host_binary_cache_sccache_role_installs_redis_capable_sccache() {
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

        let has_host_binary_cache = role
            .mounts
            .iter()
            .any(|m| m.target == "/host-binary-cache");
        if !role.sccache || role.image != "docker.io/library/rust:1.93" || !has_host_binary_cache {
            continue;
        }

        let installs_redis_sccache = role
            .extra_bootstrap
            .iter()
            .any(|c| c.contains("/host-binary-cache/sccache") && c.contains("/usr/local/bin/sccache"));
        assert!(
            installs_redis_sccache,
            "role '{}' ({}) has sccache:true, image rust:1.93, and a /host-binary-cache \
             mount — it MUST install the redis-capable sccache from /host-binary-cache to \
             /usr/local/bin/sccache to shadow the apt build (#1673 / #1677). \
             extra_bootstrap was: {:?}",
            role.name,
            path.display(),
            role.extra_bootstrap
        );
        checked += 1;
    }

    assert!(
        checked >= 3,
        "expected at least 3 roles to satisfy the filter \
         (reviewer-mechanical-agentry, archaeologist-claude-agentry, auditor-claude-agentry) \
         but only {checked} did — the filter or seed files may have changed"
    );
}
