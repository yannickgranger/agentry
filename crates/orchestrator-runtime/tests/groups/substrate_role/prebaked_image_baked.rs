//! Split-brain fence for the `AgentRole.prebaked` zero-spawn-install flag.
//!
//! A `prebaked` role SKIPS the spawn-time package install entirely (RFC §5):
//! the baked image-class must already embed everything the role would have
//! installed. If a role declares `prebaked: true` but runs on a stock image —
//! or on a baked class that does NOT bake the baseline (`jq` was the last gap,
//! added per the `coder_image_bakes_jq` manifest fence) — the coder loses those
//! tools at runtime with no spawn-time install to recover them.
//!
//! This fence ties the role flag (`seed/roles/*.json`) to the manifest truth
//! (`provisioning/agentry.substrate.json`), so the two cannot drift: every
//! `prebaked` role MUST reference a manifest-declared image-class that bakes
//! `jq`. It is the runtime mirror of `coder_image_bakes_jq` (which guards the
//! manifest side in `provisioning-cli`).

use orchestrator_types::AgentRole;
use provisioning_model::SubstrateSpec;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    // crates/orchestrator-runtime -> repo root.
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize repo root from CARGO_MANIFEST_DIR")
}

/// The baseline package every prebaked class must bake so the spawn-time
/// install can be dropped — the last gap closed by the jq bake (PR #2152).
/// `bash` / `coreutils` come from the debian/rust base; `ca-certificates` is
/// already baked; `jq` is the one this fence pins.
const REQUIRED_BAKED_PACKAGE: &str = "jq";

/// Binaries the debian/rust base image provides without an apt install, so a
/// prebaked role may declare them even though the class does not bake them.
const BASE_PROVIDED: &[&str] = &["bash", "coreutils"];

#[test]
fn every_prebaked_role_runs_on_a_baked_class_that_bakes_the_baseline() {
    let root = repo_root();

    let manifest_raw = std::fs::read_to_string(root.join("provisioning/agentry.substrate.json"))
        .expect("read committed substrate manifest");
    let spec: SubstrateSpec =
        serde_json::from_str(&manifest_raw).expect("committed manifest must deserialize");

    let roles_dir = root.join("seed/roles");
    let mut checked = 0usize;
    for entry in std::fs::read_dir(&roles_dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", roles_dir.display()))
    {
        let path = entry.expect("dir entry").path();
        let file_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) if n.ends_with(".json") => n.to_string(),
            _ => continue,
        };
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let role: AgentRole =
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {file_name}: {e}"));

        if !role.prebaked {
            continue;
        }
        checked += 1;

        let class = spec
            .images
            .iter()
            .find(|i| i.produces.name() == role.image.name())
            .unwrap_or_else(|| {
                panic!(
                    "role '{}' ({file_name}) is prebaked but its image {} is not a \
                     manifest-declared baked class — a prebaked role MUST run on a baked \
                     image-class (provisioning/agentry.substrate.json)",
                    role.name,
                    role.image.name(),
                )
            });

        assert!(
            class.packages.iter().any(|p| p == REQUIRED_BAKED_PACKAGE),
            "role '{}' ({file_name}) is prebaked (no spawn-time install) but its baked \
             class {} does not bake `{REQUIRED_BAKED_PACKAGE}` — the role would lose it at \
             runtime; bake it into the class before marking the role prebaked",
            role.name,
            role.image.name(),
        );

        // Beyond the baseline: every binary the role itself declares (plus
        // `sccache`, which the spawner auto-adds when the role opts in) must be
        // baked into the class — a prebaked role has no spawn-time install to
        // recover a missing tool. Allowed sources: the class's `packages` (apt),
        // its `smoke_tools` (builder/bootstrap binaries), or the base image
        // (`bash` / `coreutils`). This is what would have caught
        // `preflight-criterion` losing `ripgrep` on migration to `agentry-agent`.
        let mut effective: Vec<String> = role.binaries.clone();
        if role.sccache && !effective.iter().any(|b| b == "sccache") {
            effective.push("sccache".to_string());
        }
        for bin in &effective {
            let baked = class.packages.iter().any(|p| p == bin)
                || class.smoke_tools.iter().any(|t| t == bin)
                || BASE_PROVIDED.contains(&bin.as_str());
            assert!(
                baked,
                "role '{}' ({file_name}) is prebaked but its baked class {} does not bake \
                 `{bin}` (not in packages, smoke_tools, or the base image) — the role would \
                 lose it at runtime; bake it into the class before marking the role prebaked",
                role.name,
                role.image.name(),
            );
        }
    }

    assert!(
        checked >= 1,
        "expected at least one prebaked role (coder-claude-agentry) in seed/roles/; \
         found none — the scan filter or the flag is likely broken",
    );
}
