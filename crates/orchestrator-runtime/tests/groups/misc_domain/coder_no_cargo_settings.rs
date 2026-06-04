//! Fences the coder "no compile-to-guess" rule (#1365 seam 7d).
//!
//! The coder's per-role `allowed_tools` excludes cargo, but Claude unions
//! `~/.claude/settings.json::permissions.allow` with `--allowedTools` — so a
//! `Bash(*)` wildcard in the MOUNTED settings would defeat the per-role fence
//! and let the coder run `cargo`/`rustc` (or escape via `sh -c '...'`). That is
//! the compile-to-guess failure: it burns container budget, fills disk, and
//! runs 2-3× longer than reading the code. These tests pin that the coder roles
//! mount a dedicated locked-down settings.json carrying NO `Bash(*)`.

use std::path::PathBuf;

fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR = <root>/crates/orchestrator-runtime
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize repo root")
}

fn read_json(rel: &str) -> serde_json::Value {
    let p = repo_root().join(rel);
    let s = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("parse {}: {e}", p.display()))
}

fn str_array(v: &serde_json::Value, key: &str) -> Vec<String> {
    v["permissions"][key]
        .as_array()
        .unwrap_or_else(|| panic!("permissions.{key} array"))
        .iter()
        .map(|x| x.as_str().expect("string entry").to_string())
        .collect()
}

#[test]
fn coder_roles_mount_dedicated_locked_settings() {
    for role in ["coder-claude-agentry-v1", "coder-doc-claude-agentry-v1"] {
        let v = read_json(&format!("seed/roles/{role}.json"));
        let mounts = v["mounts"].as_array().expect("mounts array");
        let settings = mounts
            .iter()
            .find(|m| m["target"] == "/root/.claude/settings.json")
            .unwrap_or_else(|| panic!("{role}: no settings.json mount"));
        let source = settings["source"].as_str().expect("mount source string");
        assert!(
            source.ends_with("claude-container-settings-coder.json"),
            "{role}: settings mount must be the locked coder variant, got {source}"
        );
    }
}

#[test]
fn coder_settings_template_has_no_bash_wildcard_and_denies_cargo() {
    let v = read_json("containers/claude/container-settings-coder.json");
    let allow = str_array(&v, "allow");
    assert!(
        !allow.iter().any(|p| p == "Bash(*)"),
        "coder settings.json must NOT contain the Bash(*) wildcard (it defeats the per-role fence): {allow:?}"
    );
    assert!(
        !allow
            .iter()
            .any(|p| p.contains("Bash") && p.contains("cargo")),
        "coder settings.json allow must not permit cargo: {allow:?}"
    );
    let deny = str_array(&v, "deny");
    assert!(
        deny.iter().any(|p| p == "Bash(cargo:*)"),
        "coder settings.json must deny Bash(cargo:*) (defense-in-depth): {deny:?}"
    );
}

/// The coder containers KEEP the RTK `PreToolUse` hook — token optimization is
/// most valuable on the fleet's heaviest, recon-intensive role, not least so.
/// The hook rewrites discovery commands to their `rtk <cmd>` form (`grep` →
/// `rtk grep`, `git diff` → `rtk git diff`, `cat`/`head`/`tail` → `rtk read`),
/// so the coder's restrictive `allowed_tools` MUST carry those rewritten forms
/// — otherwise the rewritten command matches no allowlist entry and is rejected
/// `requires approval`, blinding recon (the #1588 regression). The corrective
/// is to keep RTK + align the allowlist, NOT to strip RTK. The rtk forms must
/// never re-admit a compile path (`rtk cargo` stays unlisted; the deny stands).
#[test]
fn coder_settings_keep_rtk_hook_and_allowlist_is_rtk_aligned() {
    let v = read_json("containers/claude/container-settings-coder.json");
    let pre = v["hooks"]["PreToolUse"].as_array();
    assert!(
        pre.map(|a| !a.is_empty()).unwrap_or(false),
        "coder settings.json must KEEP the RTK PreToolUse hook (token optimization on the coder, #1588): {:?}",
        v["hooks"]
    );
    for role in ["coder-claude-agentry-v1", "coder-doc-claude-agentry-v1"] {
        let r = read_json(&format!("seed/roles/{role}.json"));
        let at: Vec<String> = r["allowed_tools"]
            .as_array()
            .unwrap_or_else(|| panic!("{role}: allowed_tools array"))
            .iter()
            .map(|x| x.as_str().expect("string").to_string())
            .collect();
        for needed in [
            "Bash(rtk grep:*)",
            "Bash(rtk git diff:*)",
            "Bash(rtk git show:*)",
            "Bash(rtk read:*)",
        ] {
            assert!(
                at.iter().any(|p| p == needed),
                "{role}: allowed_tools must carry {needed} to match the RTK rewrite (#1588): {at:?}"
            );
        }
        assert!(
            !at.iter()
                .any(|p| p.contains("rtk") && (p.contains("cargo") || p.contains("rustc"))),
            "{role}: no rtk-prefixed cargo/rustc form may appear (the compile path stays denied): {at:?}"
        );
    }
}

#[test]
fn coder_allowed_tools_excludes_cargo_and_wildcard() {
    let v = read_json("seed/roles/coder-claude-agentry-v1.json");
    let at: Vec<String> = v["allowed_tools"]
        .as_array()
        .expect("allowed_tools array")
        .iter()
        .map(|x| x.as_str().expect("string").to_string())
        .collect();
    assert!(
        !at.iter().any(|p| p == "Bash(*)"),
        "coder allowed_tools must not carry Bash(*): {at:?}"
    );
    assert!(
        !at.iter()
            .any(|p| { p.contains("cargo") || p.contains("rustc") || p.contains("quality-fast") }),
        "coder allowed_tools must carry no in-container compile path \
         (no cargo/rustc/quality-fast) — the coder reads code, it does not \
         compile; compilation belongs to reviewer-mechanical: {at:?}"
    );
}

/// The agentry self-host `.agentry/profile.toml` keeps `[coder].tool_packs`
/// empty. `spawner::augment_role_with_profile` APPENDS the profile's coder
/// packs onto the seed role at spawn, so a non-empty value here re-attaches a
/// compile pack the seed role dropped — the second injection point behind the
/// "coder never compiles" rule. Parsing through the real `parse_profile_toml`
/// also proves the file stays a valid profile.
#[test]
fn agentry_self_profile_coder_carries_no_compile_pack() {
    let p = repo_root().join(".agentry/profile.toml");
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
    let profile =
        orchestrator_types::parse_profile_toml(&text).expect("parse .agentry/profile.toml");
    assert!(
        profile.coder.tool_packs.is_empty(),
        "agentry self-host .agentry/profile.toml [coder].tool_packs must be empty — \
         spawn-time augmentation appends profile packs onto the role, so a non-empty \
         value re-attaches a compile pack the seed role dropped and the coder compiles \
         again: {:?}",
        profile.coder.tool_packs,
    );
}
