//! Issue #1000 — pure-predicate partition test for the daemon-side
//! ready-set filter.
//!
//! The Redis-backed [`partition_by_precondition`] and
//! [`synthesize_precondition_skip`] are not exercised here — they
//! fetch role records and push trace events, both of which need a
//! live Redis. Their behavior is end-to-end-observed via the brief
//! dispatched against `ac-verifier-claude-agentry-v1.json` etc.;
//! this file pins the pure decision (`precondition_runnable`) that
//! the partition helper delegates to per role.

use orchestrator_runtime::daemon::precondition_runnable;
use orchestrator_types::{
    AgentRole, Brief, PackageManager, PermitScope, RoleName, RolePrecondition, SubstrateClass,
    ToolAllowlist, VersionedRef,
};
use serde_json::json;

fn role_with_precondition(precondition: Option<RolePrecondition>) -> AgentRole {
    AgentRole {
        name: RoleName("test-role".to_string()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "docker.io/library/debian:trixie-slim".to_string(),
        substrate_class: SubstrateClass::default(),
        package_manager: PackageManager::Apt,
        entrypoint_script: "#!/bin/sh\nexit 0\n".to_string(),
        exitpoint_script: None,
        binaries: vec![],
        mcp_servers: vec![],
        tool_allowlist: ToolAllowlist(vec![]),
        allowed_tools: None,
        permit_scope: PermitScope(vec![]),
        passthru_env: vec![],
        mounts: vec![],
        workspace_mount: None,
        sccache: false,
        precondition,
        extra_bootstrap: vec![],
        tool_packs: vec![],
    }
}

fn brief_with_payload(payload: serde_json::Value) -> Brief {
    Brief::new(
        "test",
        VersionedRef {
            name: "agentry-self-host-v0".to_string(),
            version: 1,
        },
        payload,
    )
}

#[test]
fn role_without_precondition_is_always_runnable() {
    let role = role_with_precondition(None);
    let brief = brief_with_payload(json!({}));
    assert!(precondition_runnable(&role, &brief));
}

#[test]
fn role_runnable_when_precondition_satisfied() {
    let role = role_with_precondition(Some(RolePrecondition::RequiresBundlePath {
        ptr: "/acceptance_criteria".to_string(),
    }));
    let brief = brief_with_payload(json!({ "acceptance_criteria": ["a", "b"] }));
    assert!(precondition_runnable(&role, &brief));
}

#[test]
fn role_not_runnable_when_precondition_unsatisfied_empty_array() {
    let role = role_with_precondition(Some(RolePrecondition::RequiresBundlePath {
        ptr: "/acceptance_criteria".to_string(),
    }));
    let brief = brief_with_payload(json!({ "acceptance_criteria": [] }));
    assert!(!precondition_runnable(&role, &brief));
}

#[test]
fn role_not_runnable_when_precondition_unsatisfied_missing_key() {
    let role = role_with_precondition(Some(RolePrecondition::RequiresBundlePath {
        ptr: "/acceptance_criteria".to_string(),
    }));
    let brief = brief_with_payload(json!({ "other_field": "value" }));
    assert!(!precondition_runnable(&role, &brief));
}

#[test]
fn role_not_runnable_when_precondition_unsatisfied_null() {
    let role = role_with_precondition(Some(RolePrecondition::RequiresBundlePath {
        ptr: "/acceptance_criteria".to_string(),
    }));
    let brief = brief_with_payload(json!({ "acceptance_criteria": null }));
    assert!(!precondition_runnable(&role, &brief));
}
