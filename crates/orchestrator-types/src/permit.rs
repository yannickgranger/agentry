//! WorkPermit — the signed permission for one agent to perform one brief's role.
//!
//! Based on the AEGIS pattern (salvaged from v1 `agency-aegis`). Signing is
//! added in M3; M0 ships an unsigned structural draft so the runtime shape
//! is fixed early.

pub use crate::role::{AllowedTools, PermitScope, ToolAllowlist};
use crate::{brief::BriefId, role::RoleName, team::PermitOverrides, Ts};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkPermit {
    /// Permit id; unique per mint.
    pub permit_id: String,
    /// Agent session id this permit binds to.
    pub agent_id: String,
    /// Role the permit covers.
    pub role: RoleName,
    /// Brief the agent is working on.
    pub brief: BriefId,
    /// Which tools the agent may call.
    pub tool_allowlist: ToolAllowlist,
    /// Pre-spawn `claude --allowedTools` patterns, copied through from the
    /// role at mint time. Distinct from `tool_allowlist` and intentionally
    /// NOT auto-synchronized — see [`AllowedTools`] docs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<AllowedTools>,
    /// Capability scopes (fs, net, …).
    pub permit_scope: PermitScope,
    /// Budget — duplicated from the brief, locked at mint time.
    pub max_tokens: Option<u64>,
    pub max_wall_seconds: Option<u64>,
    pub max_usd: Option<f64>,
    /// When the permit expires (hard wall).
    pub expires_at: Ts,
    /// When the permit was minted.
    pub issued_at: Ts,
    /// ed25519 signature — populated in M3.
    #[serde(default)]
    pub signature: Option<String>,
}

impl WorkPermit {
    /// Check if a tool is in the allowlist.
    #[must_use]
    pub fn allows(&self, tool: &str) -> bool {
        self.tool_allowlist.contains(tool)
    }
}

/// Apply a `PermitOverrides` payload to an already-minted permit, in place.
///
/// Orthogonal narrowing:
/// - `fs_write` non-empty → drop all existing `fs:write:*` scope entries and
///   add `fs:write:<p>` for each listed path (intersection becomes the list).
/// - `fs_read` the same.
/// - `tool_allowlist` non-empty → intersect the permit's allowlist with the
///   override list (permit keeps only tools present in BOTH).
///
/// Empty fields are no-ops (baseline scope preserved).
pub fn apply_overrides(permit: &mut WorkPermit, o: &PermitOverrides) {
    if !o.fs_write.is_empty() {
        permit
            .permit_scope
            .0
            .retain(|s| !s.starts_with("fs:write:"));
        for p in &o.fs_write {
            permit.permit_scope.0.push(format!("fs:write:{p}"));
        }
    }
    if !o.fs_read.is_empty() {
        permit.permit_scope.0.retain(|s| !s.starts_with("fs:read:"));
        for p in &o.fs_read {
            permit.permit_scope.0.push(format!("fs:read:{p}"));
        }
    }
    if !o.tool_allowlist.is_empty() {
        use std::collections::HashSet;
        let want: HashSet<&String> = o.tool_allowlist.iter().collect();
        permit.tool_allowlist.0.retain(|t| want.contains(t));
    }
}

/// Canonical resolver for the `fs:write:*` half of a permit's scope. This is
/// the ONE place that decides whether a write tool's target path is in scope;
/// `check_tool_call` delegates here so the allowlist check and the scope check
/// never drift into a split-brain.
///
/// It performs ONLY the filesystem-write scope check — it does NOT consult
/// `tool_allowlist` / [`WorkPermit::allows`]. Tool-name bounding is enforced
/// upstream by `claude --allowedTools` and (post-hoc) by `check_tool_call`'s
/// allowlist gate.
///
/// A tool counts as a write tool when its lowercased name is `write` or
/// `edit`. A write tool whose `args` carry a string `path` must match at least
/// one of the permit's `fs:write:` scope entries (see
/// [`fs_write_scope_authorizes`]); if none match, returns `Err`. A non-write
/// tool, or a write tool whose `args` carry no string `path`, returns `Ok(())`.
pub fn check_permit_scope(
    permit: &WorkPermit,
    tool: &str,
    args: &serde_json::Value,
) -> Result<(), String> {
    const WRITE_TOOLS: &[&str] = &["write", "edit"];
    if !WRITE_TOOLS.contains(&tool.to_lowercase().as_str()) {
        return Ok(());
    }
    let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
        return Ok(());
    };
    let allowed = permit
        .permit_scope
        .0
        .iter()
        .any(|entry| fs_write_scope_authorizes(entry, path));
    if allowed {
        Ok(())
    } else {
        Err(format!("fs:write scope denied: {path}"))
    }
}

/// Whether ONE `fs:write:` scope entry authorizes `candidate`.
///
/// Strip the `fs:write:` prefix to obtain the allowed pattern; an entry
/// without that prefix can never authorize a write. A pattern ending in `/**`
/// is a prefix glob: drop the two trailing asterisks (the prefix still ends in
/// the slash) and the candidate matches when it `starts_with` that prefix.
/// Otherwise the candidate must equal the pattern exactly. So
/// `fs:write:/workspace/**` authorizes `/workspace/crates/foo/src/bar.rs` and
/// rejects `/etc/passwd`, while `fs:write:/workspace/Cargo.toml` authorizes
/// only that exact path.
fn fs_write_scope_authorizes(entry: &str, candidate: &str) -> bool {
    let Some(pattern) = entry.strip_prefix("fs:write:") else {
        return false;
    };
    if let Some(prefix) = pattern.strip_suffix("**") {
        candidate.starts_with(prefix)
    } else {
        candidate == pattern
    }
}

/// Check if a tool call is permitted. Returns Ok(()) on allow; Err(reason) on block.
/// Rules:
///   1. `tool` must be in `permit.tool_allowlist`.
///   2. The filesystem-write scope is resolved by [`check_permit_scope`] — the
///      single canonical resolver — and its `Err` is propagated.
pub fn check_tool_call(
    permit: &WorkPermit,
    tool: &str,
    args: &serde_json::Value,
) -> Result<(), String> {
    if !permit.allows(tool) {
        return Err(format!("unauthorized tool call: {tool}"));
    }
    check_permit_scope(permit, tool, args)?;
    Ok(())
}
