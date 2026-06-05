use orchestrator_types::AgentRole;
use std::path::PathBuf;

/// Fence: reviewer-mechanical-agentry MUST declare `container_redis_url` so
/// the spawner injects `AGENTRY_REDIS__URL` pointing at the dedicated isolated
/// test redis (`agentry-test-redis`) rather than the state redis. Without this
/// override, `cargo test` inside the reviewer container has NO reachable redis
/// and every `*_real_redis` test silently skips — false confidence.
///
/// The fence fails loudly rather than silently so a reviewer or CI run surfaces
/// the misconfiguration before it reaches the fleet.
#[test]
fn reviewer_mechanical_has_container_redis_url() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let role_path = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR")
        .join("seed/roles/reviewer-mechanical-agentry-v1.json");

    assert!(
        role_path.exists(),
        "seed/roles/reviewer-mechanical-agentry-v1.json not found at {}",
        role_path.display()
    );

    let text = std::fs::read_to_string(&role_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", role_path.display()));
    let role: AgentRole =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", role_path.display()));

    let url = role.container_redis_url.as_deref().unwrap_or_else(|| {
        panic!(
            "reviewer-mechanical-agentry must declare container_redis_url — \
             the spawner uses this to inject AGENTRY_REDIS__URL pointing at \
             agentry-test-redis so cargo test runs real-infra tests against \
             the isolated test redis, never the state redis"
        )
    });

    assert!(
        url.contains("agentry-test-redis"),
        "reviewer-mechanical-agentry container_redis_url must point at agentry-test-redis, \
         got: {url}"
    );
}

/// Fence: roles that declare `container_redis_url` MUST be on `agentry-net`
/// (all spawner-managed containers already join it) so the test-redis container
/// name resolves. This test verifies no role sets an unreachable loopback
/// address in the override — that would route to the container's own loopback,
/// not the test-redis.
#[test]
fn container_redis_url_is_not_loopback() {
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

        if let Some(ref url) = role.container_redis_url {
            let is_loopback = url.contains("127.0.0.1")
                || url.contains("localhost")
                || url.contains("::1");
            assert!(
                !is_loopback,
                "role '{}' ({}) has container_redis_url={url:?} which is a loopback address — \
                 the container's loopback is not the host; use the agentry-net container name \
                 (e.g. redis://agentry-test-redis:6379)",
                role.name,
                path.display()
            );
        }
    }
}
