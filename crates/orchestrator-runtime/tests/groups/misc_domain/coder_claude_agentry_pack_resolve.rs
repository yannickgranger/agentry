//! The seeded `coder-claude-agentry-v1` role carries NO compile tool pack.
//!
//! Doctrine (CLAUDE.md ## Coders read code; they do not compile, and spec
//! `allowed_tools.md` INV-allowed_tools-coder-settings-no-bash-wildcard): the
//! coder container ships no Rust toolchain and has no in-container compile
//! path. The former `quality-fast` pack shelled `cargo` inside the coder; it
//! has been removed so compilation belongs solely to the
//! `reviewer-mechanical-agentry` verifier tier. Deserialising the seed as a
//! real `AgentRole` also proves the on-disk JSON is still a valid role.

use orchestrator_types::AgentRole;
use std::path::PathBuf;

fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .expect("workspace root from CARGO_MANIFEST_DIR")
}

fn read_seed_role() -> AgentRole {
    let path = workspace_root()
        .join("seed")
        .join("roles")
        .join("coder-claude-agentry-v1.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("deserialize coder-claude-agentry-v1.json: {e}"))
}

/// The seeded role declares an empty `tool_packs` list — no compile pack.
/// A future reseed that re-attaches `quality-fast` (or any pack that shells
/// cargo inside the coder) re-introduces the compile-to-guess loop and fails
/// here.
#[test]
fn seeded_coder_role_carries_no_compile_pack() {
    let role = read_seed_role();
    assert_eq!(role.name.0, "coder-claude-agentry");
    assert!(
        role.tool_packs.is_empty(),
        "coder must carry NO tool pack — compilation belongs to \
         reviewer-mechanical, not the coder container; got {:?}",
        role.tool_packs,
    );
}
