use std::path::PathBuf;

/// Issue #175 fence: any role that bind-mounts a host-built runner binary
/// (`${HOME}/.local/bin/<name>-runner`) MUST use a glibc 2.41+ base image.
/// The host build target (currently Fedora 43, glibc 2.42) emits
/// `GLIBC_2.39` symbols; both `alpine` (musl, no glibc) and `bookworm-slim`
/// (glibc 2.36) fail dynamic-linker resolution before `main()`, the
/// runner's `DoneGuard` never registers, and the spawner synthesises a
/// bare "agent exited without done event" verdict from the linker's exit
/// code.
///
/// Two images are accepted: `debian:trixie-slim` (minimal, used by roles
/// that only exec the runner) and `rust:1.96` (trixie-based, includes
/// a Rust toolchain — used by heavy roles like `archaeologist`,
/// `coder-claude`, `auditor` that also run cargo/clippy inside the
/// container). Both ship glibc 2.41+ via the trixie base.
///
/// The original #175 fix only patched the four then-existing affected
/// roles and this fence read `image != alpine`. The May 2026 runner-pivot
/// (`brf_runner_pivot_migrate_*`) lifted `pr-rebaser-agentry` and
/// `preflight-criterion-agentry` out of `seed.rs` into `seed/roles/*.json`,
/// carrying their pre-#175 `bookworm-slim` value across — which the
/// negative-assertion fence did not catch. The positive set-membership
/// assertion below closes that gap and catches every future copy-paste
/// of a stale image.
#[test]
fn host_built_binary_mount_uses_runner_host_image() {
    const GLIBC_COMPATIBLE_HOST_RUNNER_IMAGES: &[&str] = &[
        "docker.io/library/debian:trixie-slim",
        "docker.io/library/rust:1.96",
        // The baked image-classes (RFC §5, provisioning/agentry.substrate.json)
        // inherit the glibc-compatible bases above: localhost/agentry-agent is
        // built FROM debian:trixie-slim, localhost/agentry-toolchain FROM rust:1.96.
        "localhost/agentry-agent",
        "localhost/agentry-toolchain",
    ];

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
            // The host-built runner pattern is `${HOME}/.local/bin/<name>-runner`
            // (a Rust binary cargo-installed on the host). The companion
            // `${HOME}/.local/bin/claude` mount uses the same directory but
            // is a Node.js CLI and runs fine on any glibc image including
            // `rust:1.96` (trixie-based) — so we filter on the `-runner`
            // suffix, not the `.local/bin/` prefix.
            if !(source.contains("/.local/bin/") && source.ends_with("-runner")) {
                continue;
            }

            assert!(
                GLIBC_COMPATIBLE_HOST_RUNNER_IMAGES.contains(&image),
                "role file {} mounts host-built runner from {} but uses image {} \
                 — must be one of {GLIBC_COMPATIBLE_HOST_RUNNER_IMAGES:?} \
                 (see #175: host glibc 2.42 emits GLIBC_2.39 symbols that \
                 bookworm-slim 2.36 and alpine musl cannot resolve)",
                path.display(),
                source,
                image,
            );
        }
    }
}
