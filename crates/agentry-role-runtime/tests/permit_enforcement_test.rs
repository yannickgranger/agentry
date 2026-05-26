//! In-sandbox fs:write scope enforcement for the coder runner
//! (RFC #722 R1, slice 2/3 of #724).
//!
//! Covers `scope_violation` (the pure per-line scope check the claude
//! stream loop enforces) and `parse_work_permit` (the bundle `/permit`
//! deserializer that feeds `init_permit`). Peer test crate because agentry
//! bans inline `#[cfg(test)]` under `src/`.

use agentry_role_runtime::bundle::parse_work_permit;
use agentry_role_runtime::claude::scope_violation;
use orchestrator_types::{now, BriefId, PermitScope, RoleName, ToolAllowlist, WorkPermit};
use serde_json::json;

/// A coder permit whose only `fs:write` scope entry is the workspace prefix
/// glob. `tool_allowlist` is empty by design (the coder's tool-NAME bounding
/// lives entirely in `claude --allowedTools`; `scope_violation` enforces
/// only the PATH scope via `check_permit_scope`).
fn coder_permit() -> WorkPermit {
    WorkPermit {
        permit_id: "prm_enf".into(),
        agent_id: "agt_enf".into(),
        role: RoleName("coder".into()),
        brief: BriefId("brf_enf".into()),
        tool_allowlist: ToolAllowlist(Vec::new()),
        allowed_tools: None,
        permit_scope: PermitScope(vec!["fs:write:/workspace/**".to_string()]),
        max_tokens: None,
        max_wall_seconds: None,
        max_usd: None,
        expires_at: now(),
        issued_at: now(),
        signature: None,
    }
}

/// One claude `assistant` stream line carrying a single `tool_use` block —
/// PascalCase tool name, target path under `input.file_path`.
fn assistant_tool_use(name: &str, file_path: &str) -> String {
    json!({
        "type": "assistant",
        "message": {
            "content": [
                { "type": "tool_use", "name": name, "input": { "file_path": file_path } }
            ]
        }
    })
    .to_string()
}

#[test]
fn edit_in_scope_returns_none() {
    let p = coder_permit();
    let line = assistant_tool_use("Edit", "/workspace/crates/foo.rs");
    assert_eq!(scope_violation(&p, &line), None);
}

#[test]
fn edit_outside_scope_returns_offending_tool_and_path() {
    let p = coder_permit();
    let line = assistant_tool_use("Edit", "/etc/passwd");
    assert_eq!(
        scope_violation(&p, &line),
        Some(("Edit".to_string(), "/etc/passwd".to_string()))
    );
}

#[test]
fn write_in_scope_returns_none() {
    let p = coder_permit();
    let line = assistant_tool_use("Write", "/workspace/x");
    assert_eq!(scope_violation(&p, &line), None);
}

#[test]
fn read_is_not_a_write_tool_so_any_path_is_in_scope() {
    let p = coder_permit();
    let line = assistant_tool_use("Read", "/etc/passwd");
    assert_eq!(scope_violation(&p, &line), None);
}

#[test]
fn non_assistant_line_returns_none() {
    let p = coder_permit();
    let line = json!({ "type": "result", "result": "done" }).to_string();
    assert_eq!(scope_violation(&p, &line), None);
}

#[test]
fn assistant_without_tool_use_returns_none() {
    let p = coder_permit();
    let line = json!({
        "type": "assistant",
        "message": { "content": [ { "type": "text", "text": "thinking out loud" } ] }
    })
    .to_string();
    assert_eq!(scope_violation(&p, &line), None);
}

#[test]
fn parse_work_permit_reads_serialized_permit() {
    let p = coder_permit();
    let bundle = json!({ "permit": serde_json::to_value(&p).expect("serialize permit") });
    assert_eq!(parse_work_permit(&bundle), Some(p));
}

#[test]
fn parse_work_permit_absent_permit_returns_none() {
    let bundle = json!({ "brief": { "id": "brf_enf" } });
    assert_eq!(parse_work_permit(&bundle), None);
}
