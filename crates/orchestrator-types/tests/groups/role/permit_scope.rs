use orchestrator_types::{
    check_permit_scope, check_tool_call, now, BriefId, PermitScope, RoleName, ToolAllowlist,
    WorkPermit,
};
use serde_json::json;

fn permit(tool_allowlist: &[&str], scope: &[&str]) -> WorkPermit {
    WorkPermit {
        permit_id: "prm_scope".into(),
        agent_id: "agt_scope".into(),
        role: RoleName("coder".into()),
        brief: BriefId("brf_scope".into()),
        tool_allowlist: ToolAllowlist(tool_allowlist.iter().map(|s| (*s).to_string()).collect()),
        allowed_tools: None,
        permit_scope: PermitScope(scope.iter().map(|s| (*s).to_string()).collect()),
        max_tokens: None,
        max_wall_seconds: None,
        max_usd: None,
        expires_at: now() + chrono::Duration::hours(1),
        issued_at: now(),
        signature: None,
    }
}

#[test]
fn scope_glob_authorizes_path_under_prefix() {
    let p = permit(&["edit"], &["fs:write:/workspace/**"]);
    assert!(check_permit_scope(
        &p,
        "edit",
        &json!({"path": "/workspace/crates/foo/src/bar.rs"})
    )
    .is_ok());
}

#[test]
fn scope_denies_path_outside_every_entry() {
    let p = permit(&["edit"], &["fs:write:/workspace/**"]);
    assert!(check_permit_scope(&p, "edit", &json!({"path": "/etc/passwd"})).is_err());
}

#[test]
fn scope_exact_entry_authorizes_only_exact_path() {
    let p = permit(&["write"], &["fs:write:/workspace/Cargo.toml"]);
    assert!(check_permit_scope(&p, "write", &json!({"path": "/workspace/Cargo.toml"})).is_ok());
    assert!(check_permit_scope(&p, "write", &json!({"path": "/workspace/Cargo.lock"})).is_err());
}

#[test]
fn scope_non_write_tool_is_ok_regardless_of_path() {
    let p = permit(&["read"], &["fs:write:/workspace/**"]);
    assert!(check_permit_scope(&p, "read", &json!({"path": "/etc/passwd"})).is_ok());
}

#[test]
fn scope_write_tool_without_path_arg_is_ok() {
    let p = permit(&["edit"], &["fs:write:/workspace/**"]);
    assert!(check_permit_scope(&p, "edit", &json!({"content": "hi"})).is_ok());
}

#[test]
fn check_tool_call_blocks_tool_absent_from_allowlist() {
    let p = permit(&["read"], &["fs:write:/workspace/**"]);
    assert!(check_tool_call(&p, "edit", &json!({"path": "/workspace/x.rs"})).is_err());
}

#[test]
fn check_tool_call_delegates_scope_denial() {
    let p = permit(&["edit"], &["fs:write:/workspace/**"]);
    assert!(check_tool_call(&p, "edit", &json!({"path": "/etc/passwd"})).is_err());
}
