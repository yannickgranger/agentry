//! Enumerates workspace member package names via `cargo metadata`.
//! Consumed by `quality-mech` to expand root-level file changes into the full
//! crate list; exposes 2 pub items (1 live, 1 test-only pure helper).

use anyhow::{anyhow, Result};
use std::collections::{BTreeSet, HashSet};
use std::process::Command;

/// List every workspace member's package name via `cargo metadata`.
/// Used by `quality-mech` when a workspace-root file changes (e.g.
/// `Cargo.toml` at the repo root, `Cargo.lock`, `rust-toolchain.toml`)
/// — root-level changes affect every crate, so scoping would miss
/// regressions and we fall back to the full member list.
pub fn workspace_member_names() -> Result<Vec<String>> {
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| anyhow!("failed to spawn cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| anyhow!("failed to parse cargo metadata JSON: {e}"))?;
    workspace_member_names_from_metadata(&metadata)
}

/// Pure helper for `workspace_member_names`. Exposed for tests.
pub fn workspace_member_names_from_metadata(metadata: &serde_json::Value) -> Result<Vec<String>> {
    let ws_member_ids: HashSet<String> = metadata
        .get("workspace_members")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("cargo metadata: workspace_members missing or not an array"))?
        .iter()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();

    let packages = metadata
        .get("packages")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("cargo metadata: packages missing or not an array"))?;

    let mut names: BTreeSet<String> = BTreeSet::new();
    for pkg in packages {
        let id = pkg.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if ws_member_ids.contains(id) {
            if let Some(name) = pkg.get("name").and_then(|v| v.as_str()) {
                names.insert(name.to_string());
            }
        }
    }
    Ok(names.into_iter().collect())
}
