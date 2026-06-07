//! Tests for `intake_validation::validate_brief_contract` — exercises the
//! brief-level wrapper around the B6a anchor resolver against tempdir-backed
//! spec fixtures.
//!
//! Cfdb-anchor resolution is exercised at acceptance time via
//! `scripts/arch-check.sh`; these tests deliberately do not shell out to a
//! live cfdb. Daemon-level reject + spawn-skip integration is out of scope
//! for B6b — a future evidence brief observes the Failed verdict end-to-end.

use async_trait::async_trait;
use orchestrator_runtime::anchor_resolver::ResolverContext;
use orchestrator_runtime::intake_validation::{
    topology_supports_verification, validate_brief_contract, IntakeError, IntakePort,
};
use orchestrator_types::brief::{Brief, BriefId};
use orchestrator_types::contract::{AnchorKind, Assertion, AssertionAnchor, AssertionId, Contract};
use orchestrator_types::{
    now, AgentRole, Budget, EscalationMode, PackageManager, PermitScope, RoleName, RoleRef,
    SubstrateClass, TaskShape, TeamName, TeamTopology, ToolAllowlist, VersionedRef,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn write_spec(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write spec fixture");
    path
}

fn ctx_for_specs(specs_dir: PathBuf) -> ResolverContext {
    ResolverContext {
        cfdb_db: PathBuf::from("/nonexistent/cfdb-db-for-spec-tests"),
        cfdb_keyspace: "agentry".to_string(),
        specs_dir,
    }
}

fn build_brief(contract: Option<Contract>) -> Brief {
    Brief {
        id: BriefId("brf_test_intake_validation".into()),
        project: None,
        topology: VersionedRef::new("agentry-self-host-v0", 1),
        payload: serde_json::Value::Null,
        kind: Some(TaskShape::Feature),
        contract,
        budget: Budget::default(),
        escalation: EscalationMode::Autonomous,
        parent_brief: None,
        cohort_labels: vec![],
        redeploy_required: vec![],
        submitted_by: "test".into(),
        submitted_at: now(),
    }
}

const SPEC_BODY: &str = "# FooHeading\n\nbody\n## SubHeading\n";

#[test]
fn validate_returns_empty_when_brief_has_no_contract() {
    let dir = tempdir().expect("tmp");
    let ctx = ctx_for_specs(dir.path().to_path_buf());
    let brief = build_brief(None);
    let failures = validate_brief_contract(&brief, &ctx);
    assert!(
        failures.is_empty(),
        "no contract → no anchors to resolve → empty failures, got {failures:?}"
    );
}

#[test]
fn validate_returns_empty_when_all_spec_anchors_resolve() {
    let dir = tempdir().expect("tmp");
    write_spec(dir.path(), "foo.md", SPEC_BODY);
    let ctx = ctx_for_specs(dir.path().to_path_buf());
    let contract = Contract {
        brief_id: BriefId("brf_test_intake_validation".into()),
        assertions: vec![Assertion {
            id: AssertionId("A1".into()),
            prose: "FooHeading must exist".into(),
            anchor: AssertionAnchor::SpecConcept {
                path: PathBuf::from("foo.md"),
                section: "FooHeading".into(),
            },
        }],
        precursor_artifacts: vec![],
    };
    let brief = build_brief(Some(contract));
    let failures = validate_brief_contract(&brief, &ctx);
    assert!(
        failures.is_empty(),
        "all anchors resolve → empty failures, got {failures:?}"
    );
}

#[test]
fn validate_returns_failure_when_spec_section_missing() {
    let dir = tempdir().expect("tmp");
    write_spec(dir.path(), "foo.md", SPEC_BODY);
    let ctx = ctx_for_specs(dir.path().to_path_buf());
    let contract = Contract {
        brief_id: BriefId("brf_test_intake_validation".into()),
        assertions: vec![Assertion {
            id: AssertionId("A7".into()),
            prose: "MissingHeading must exist".into(),
            anchor: AssertionAnchor::SpecConcept {
                path: PathBuf::from("foo.md"),
                section: "MissingHeading".into(),
            },
        }],
        precursor_artifacts: vec![],
    };
    let brief = build_brief(Some(contract));
    let failures = validate_brief_contract(&brief, &ctx);
    assert_eq!(failures.len(), 1, "exactly one failure expected");
    assert_eq!(
        failures[0].0,
        AssertionId("A7".into()),
        "failure must carry requested AssertionId"
    );
    assert!(
        failures[0].1.contains("no heading matching"),
        "failure reason must surface the spec resolver's diagnostic, got: {}",
        failures[0].1
    );
}

#[test]
fn validate_returns_one_failure_per_unresolved_anchor() {
    let dir = tempdir().expect("tmp");
    write_spec(dir.path(), "foo.md", SPEC_BODY);
    let ctx = ctx_for_specs(dir.path().to_path_buf());
    let contract = Contract {
        brief_id: BriefId("brf_test_intake_validation".into()),
        assertions: vec![
            Assertion {
                id: AssertionId("A1".into()),
                prose: "FooHeading present".into(),
                anchor: AssertionAnchor::SpecConcept {
                    path: PathBuf::from("foo.md"),
                    section: "FooHeading".into(),
                },
            },
            Assertion {
                id: AssertionId("A2".into()),
                prose: "SubHeading present".into(),
                anchor: AssertionAnchor::SpecConcept {
                    path: PathBuf::from("foo.md"),
                    section: "SubHeading".into(),
                },
            },
            Assertion {
                id: AssertionId("A3".into()),
                prose: "GhostHeading absent".into(),
                anchor: AssertionAnchor::SpecConcept {
                    path: PathBuf::from("foo.md"),
                    section: "GhostHeading".into(),
                },
            },
        ],
        precursor_artifacts: vec![],
    };
    let brief = build_brief(Some(contract));
    let failures = validate_brief_contract(&brief, &ctx);
    assert_eq!(
        failures.len(),
        1,
        "two resolved + one unresolved → one failure"
    );
    assert_eq!(failures[0].0, AssertionId("A3".into()));
}

#[test]
fn validate_returns_multiple_failures_when_multiple_anchors_unresolved() {
    let dir = tempdir().expect("tmp");
    write_spec(dir.path(), "foo.md", SPEC_BODY);
    let ctx = ctx_for_specs(dir.path().to_path_buf());
    let contract = Contract {
        brief_id: BriefId("brf_test_intake_validation".into()),
        assertions: vec![
            Assertion {
                id: AssertionId("A1".into()),
                prose: "miss one".into(),
                anchor: AssertionAnchor::SpecConcept {
                    path: PathBuf::from("foo.md"),
                    section: "Miss1".into(),
                },
            },
            Assertion {
                id: AssertionId("A2".into()),
                prose: "miss two".into(),
                anchor: AssertionAnchor::SpecConcept {
                    path: PathBuf::from("foo.md"),
                    section: "Miss2".into(),
                },
            },
            Assertion {
                id: AssertionId("A3".into()),
                prose: "miss three".into(),
                anchor: AssertionAnchor::SpecConcept {
                    path: PathBuf::from("foo.md"),
                    section: "Miss3".into(),
                },
            },
        ],
        precursor_artifacts: vec![],
    };
    let brief = build_brief(Some(contract));
    let failures = validate_brief_contract(&brief, &ctx);
    assert_eq!(
        failures.len(),
        3,
        "three unresolved anchors → three failures"
    );
}

fn role_ref(name: &str) -> RoleRef {
    RoleRef {
        name: RoleName(name.into()),
        version: 1,
    }
}

fn team_with_roles(role_names: &[&str]) -> TeamTopology {
    let roles: Vec<RoleRef> = role_names.iter().map(|n| role_ref(n)).collect();
    let terminal = roles
        .last()
        .cloned()
        .unwrap_or_else(|| role_ref("shipper-agentry"));
    TeamTopology {
        name: TeamName("agentry-self-host-v1".into()),
        version: 1,
        roles,
        message_graph: vec![],
        terminal_role: terminal,
        max_retries: 0,
        node_classes: HashMap::new(),
    }
}

/// Minimal `AgentRole` for topology tests — only `name`, `version`, and
/// `verified_anchor_kinds` are meaningful here.
fn agent_role(name: &str, verified_anchor_kinds: Vec<AnchorKind>) -> AgentRole {
    AgentRole {
        name: RoleName(name.into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "test".into(),
        substrate_class: SubstrateClass::Podman,
        package_manager: PackageManager::Apk,
        entrypoint_script: "#!/bin/sh".into(),
        exitpoint_script: None,
        binaries: vec![],
        mcp_servers: vec![],
        tool_allowlist: ToolAllowlist::default(),
        allowed_tools: None,
        permit_scope: PermitScope::default(),
        passthru_env: vec![],
        mounts: vec![],
        workspace_mount: None,
        sccache: false,
        precondition: None,
        extra_bootstrap: vec![],
        tool_packs: vec![],
        recon_phase: false,
        container_redis_url: None,
        verified_anchor_kinds,
    }
}

/// Stub [`IntakePort`] that serves pre-populated role records. Methods not
/// needed for topology-coverage tests panic if called.
struct StubIntakePort {
    roles: HashMap<(String, u32), AgentRole>,
}

impl StubIntakePort {
    fn with_roles(roles: Vec<AgentRole>) -> Self {
        Self {
            roles: roles
                .into_iter()
                .map(|r| ((r.name.0.clone(), r.version), r))
                .collect(),
        }
    }
}

#[async_trait]
impl IntakePort for StubIntakePort {
    async fn check_substrate_auth(
        &mut self,
    ) -> Result<
        orchestrator_runtime::auth_probe::ProbeOutcome,
        orchestrator_runtime::auth_probe::ProbeError,
    > {
        unimplemented!("not needed for topology coverage tests")
    }
    async fn emit_intake_reject(
        &mut self,
        _brief: &orchestrator_types::Brief,
        _reason_code: &str,
        _detail: String,
        _rejected_target_repo: Option<&orchestrator_types::TargetRepo>,
    ) {
        unimplemented!("not needed for topology coverage tests")
    }
    async fn emit_brief_rejected(
        &mut self,
        _brief: &orchestrator_types::Brief,
        _err: &IntakeError,
        _rejected_target_repo: Option<&orchestrator_types::TargetRepo>,
    ) {
        unimplemented!("not needed for topology coverage tests")
    }
    async fn fetch_team(
        &mut self,
        _r: &orchestrator_types::VersionedRef,
    ) -> orchestrator_infra::Result<orchestrator_types::TeamTopology> {
        unimplemented!("not needed for topology coverage tests")
    }
    async fn fetch_role(
        &mut self,
        name: &RoleName,
        version: u32,
    ) -> orchestrator_infra::Result<AgentRole> {
        self.roles
            .get(&(name.0.clone(), version))
            .cloned()
            .ok_or_else(|| orchestrator_infra::Error::NotFound {
                kind: "role",
                key: format!("{}:v{}", name, version),
            })
    }
}

#[tokio::test]
async fn topology_with_verifier_admits_behavior_anchored_brief() {
    let team = team_with_roles(&[
        "coder-claude-agentry",
        "behavior-anchor-verifier-agentry",
        "shipper-agentry",
    ]);
    let mut port = StubIntakePort::with_roles(vec![
        agent_role("coder-claude-agentry", vec![]),
        agent_role(
            "behavior-anchor-verifier-agentry",
            vec![AnchorKind::Behavior],
        ),
        agent_role("shipper-agentry", vec![]),
    ]);
    let result = topology_supports_verification(
        &mut port,
        TaskShape::BugFix.required_anchor_kinds(),
        &[AnchorKind::Behavior],
        &team,
    )
    .await;
    assert!(
        result.is_ok(),
        "role with verified_anchor_kinds=[Behavior] → gate passes, got {result:?}"
    );
}

#[tokio::test]
async fn topology_without_verifier_rejects_behavior_anchored_brief() {
    let team = team_with_roles(&[
        "coder-claude-agentry",
        "reviewer-claude-agentry",
        "shipper-agentry",
    ]);
    let mut port = StubIntakePort::with_roles(vec![
        agent_role("coder-claude-agentry", vec![]),
        agent_role("reviewer-claude-agentry", vec![]),
        agent_role("shipper-agentry", vec![]),
    ]);
    let result = topology_supports_verification(
        &mut port,
        TaskShape::Feature.required_anchor_kinds(),
        &[AnchorKind::Behavior],
        &team,
    )
    .await;
    assert!(
        matches!(result, Err(IntakeError::TopologyMissingVerifier { .. })),
        "no role with Behavior in verified_anchor_kinds → TopologyMissingVerifier, got {result:?}"
    );
}

#[tokio::test]
async fn non_behavior_anchor_kind_admits_verifier_less_topology() {
    let team = team_with_roles(&[
        "coder-claude-agentry",
        "reviewer-claude-agentry",
        "shipper-agentry",
    ]);
    let mut port = StubIntakePort::with_roles(vec![
        agent_role("coder-claude-agentry", vec![]),
        agent_role("reviewer-claude-agentry", vec![]),
        agent_role("shipper-agentry", vec![]),
    ]);
    let result = topology_supports_verification(
        &mut port,
        TaskShape::Mechanical.required_anchor_kinds(), // &[]
        &[AnchorKind::Behavior],
        &team,
    )
    .await;
    assert!(
        result.is_ok(),
        "Mechanical requires no anchors → gate skipped → Ok, got {result:?}"
    );
}

#[tokio::test]
async fn no_present_anchor_kinds_admits_verifier_less_topology() {
    let team = team_with_roles(&[
        "coder-claude-agentry",
        "reviewer-claude-agentry",
        "shipper-agentry",
    ]);
    let mut port = StubIntakePort::with_roles(vec![
        agent_role("coder-claude-agentry", vec![]),
        agent_role("reviewer-claude-agentry", vec![]),
        agent_role("shipper-agentry", vec![]),
    ]);
    let result = topology_supports_verification(
        &mut port,
        TaskShape::BugFix.required_anchor_kinds(),
        &[], // brief carries no Behavior anchors
        &team,
    )
    .await;
    assert!(
        result.is_ok(),
        "BugFix requires Behavior coverage but brief carries none → gate does not apply → Ok, got {result:?}"
    );
}

#[test]
fn validate_passes_through_behavior_anchor() {
    let dir = tempdir().expect("tmp");
    let ctx = ctx_for_specs(dir.path().to_path_buf());
    let contract = Contract {
        brief_id: BriefId("brf_test_intake_validation".into()),
        assertions: vec![Assertion {
            id: AssertionId("A1".into()),
            prose: "live target — pass-through in B6".into(),
            anchor: AssertionAnchor::Behavior {
                behavior: "a test exercises the live-target behavior".into(),
            },
        }],
        precursor_artifacts: vec![],
    };
    let brief = build_brief(Some(contract));
    let failures = validate_brief_contract(&brief, &ctx);
    assert!(
        failures.is_empty(),
        "Behavior anchors are pass-through Resolved; expected no failures, got {failures:?}"
    );
}
