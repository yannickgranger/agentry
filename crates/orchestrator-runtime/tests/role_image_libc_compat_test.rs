use std::path::PathBuf;

#[test]
fn host_built_binary_mount_requires_glibc_base_image() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let roles_dir = PathBuf::from(manifest_dir).join("../../seed/roles");

    let entries = match std::fs::read_dir(&roles_dir) {
        Ok(entries) => entries,
        Err(_) => {
            println!(
                "skipping: seed/roles directory not found at {}",
                roles_dir.display()
            );
            return;
        }
    };

    for entry in entries {
        let entry = entry.expect("read_dir entry");
        let path = entry.path();
        let file_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name.to_string(),
            None => continue,
        };
        if !file_name.ends_with(".json") {
            continue;
        }

        let bytes = std::fs::read(&path).expect("read role json");
        let value: serde_json::Value = serde_json::from_slice(&bytes).expect("parse role json");

        let image = value.get("image").and_then(|v| v.as_str()).unwrap_or("");

        let mounts = match value.get("mounts").and_then(|m| m.as_array()) {
            Some(mounts) => mounts,
            None => continue,
        };

        for mount in mounts {
            let source = match mount.get("source").and_then(|s| s.as_str()) {
                Some(s) => s,
                None => continue,
            };
            if !source.contains("/.local/bin/") {
                continue;
            }

            assert!(
                !image.starts_with("docker.io/library/alpine") && !image.starts_with("alpine:"),
                "role file {} uses non-glibc base image {} but mounts host-built binary from {}",
                path.display(),
                image,
                source
            );
        }
    }
}
