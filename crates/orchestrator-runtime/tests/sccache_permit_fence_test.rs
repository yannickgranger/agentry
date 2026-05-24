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
