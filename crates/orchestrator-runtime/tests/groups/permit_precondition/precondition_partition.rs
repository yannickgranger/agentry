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

use orchestrator_runtime::precondition::{build_precondition_skip_finding, precondition_runnable};
use orchestrator_types::{
    AgentRole, Brief, FindingOrigin, PackageManager, PermitScope, RoleName, RolePrecondition,
    Severity, SubstrateClass, ToolAllowlist, VersionedRef,
};
use serde_json::json;

fn role_with_precondition(precondition: Option<RolePrecondition>) -> AgentRole {
    AgentRole {
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName("test-role".to_string()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "docker.io/library/debian:trixie-slim".to_string().into(),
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
        recon_phase: false,
        container_redis_url: None,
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

// -- issue #1193: synthetic precondition-skip surfaces a Blocker --
//
// These tests pin the wire form of the `ReviewFinding` attached to the
// synthetic `RoleDone(ReworkNeeded)` event the daemon emits for
// precondition-skipped roles. Operator-facing observability filters
// (dashboards, log-grep, downstream classifiers) and the daemon's own
// `tracing::info!` line read `category`, `severity`, and the
// `requirements` bullet — renaming any of these silently breaks the
// surface.

#[test]
fn precondition_skip_finding_is_blocker_severity() {
    let f = build_precondition_skip_finding("ac-verifier-claude-agentry", "/acceptance_criteria");
    assert_eq!(f.severity, Severity::Blocker);
}

#[test]
fn precondition_skip_finding_category_locks_precondition_unsatisfied() {
    // Wire-form lock: the `category` field is what downstream filters
    // grep on. It must match the `PRECONDITION_UNSATISFIED_CAUSE`
    // const verbatim, which the issue #1193 acceptance criteria
    // explicitly say must stay unchanged.
    let f = build_precondition_skip_finding("ac-verifier-claude-agentry", "/acceptance_criteria");
    assert_eq!(f.category, "precondition_unsatisfied");
}

#[test]
fn precondition_skip_finding_origin_names_precondition_policy() {
    // The `Mechanical { tool, rule }` origin must name the
    // `precondition-policy` agent (sibling const) as the tool and
    // `requires_bundle_path` as the rule. This is the audit trail for
    // dashboards that group findings by tool.
    let f = build_precondition_skip_finding("ac-verifier-claude-agentry", "/acceptance_criteria");
    match f.origin {
        FindingOrigin::Mechanical { tool, rule } => {
            assert_eq!(tool, "precondition-policy");
            assert_eq!(rule.as_deref(), Some("requires_bundle_path"));
        }
        other => panic!("expected Mechanical origin; got {other:?}"),
    }
}

#[test]
fn precondition_skip_finding_message_names_role_and_pointer() {
    // Operator-visible string: must name both the role that was
    // skipped and the JSON pointer the payload needs to populate.
    // These are the two pieces of information the operator needs to
    // fix the brief and re-dispatch.
    let f = build_precondition_skip_finding("ac-verifier-claude-agentry", "/acceptance_criteria");
    assert!(
        f.message.contains("ac-verifier-claude-agentry"),
        "message must name the role; got: {}",
        f.message
    );
    assert!(
        f.message.contains("/acceptance_criteria"),
        "message must name the missing JSON pointer; got: {}",
        f.message
    );
}

#[test]
fn precondition_skip_finding_requirements_bullet_anchors_rework() {
    // Per the issue's "structured Finding of kind Blocker" framing —
    // findings populated for ReworkNeeded must carry a `requirements`
    // bullet so a rework-driven coder (or operator re-dispatch) has a
    // structured pointer to act on. Empty requirements would land the
    // brief in retry-then-fail with no operator-actionable signal.
    let f = build_precondition_skip_finding("ac-verifier-claude-agentry", "/acceptance_criteria");
    assert_eq!(
        f.requirements.len(),
        1,
        "exactly one requirements bullet (the missing payload path); got: {:?}",
        f.requirements
    );
    assert!(
        f.requirements[0].contains("/acceptance_criteria"),
        "requirements bullet must name the missing payload path; got: {}",
        f.requirements[0]
    );
}
