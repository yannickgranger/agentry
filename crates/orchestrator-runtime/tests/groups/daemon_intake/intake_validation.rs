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
    check_acceptance_command_syntax, resolve_budget_size, topology_supports_verification,
    validate_brief_contract, IntakeError, IntakePort,
};
use orchestrator_types::brief::{Brief, BriefId};
use orchestrator_types::contract::{AnchorKind, Assertion, AssertionAnchor, AssertionId, Contract};
use orchestrator_types::{
    now, AgentRole, Budget, BudgetSize, EscalationMode, PackageManager, PermitScope, RoleName,
    RoleRef, SubstrateClass, TaskShape, TeamName, TeamTopology, ToolAllowlist, VersionedRef,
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
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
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

// --- Gate 1b: acceptance-command syntax (#1626) ---------------------------
//
// A malformed `payload.acceptance` override makes reviewer-mechanical's
// `sh -c "$acceptance"` fail with a shell syntax error on every rework
// iteration — the command is in the brief payload, not the coder's diff, so no
// coder rework can fix it; the brief grinds to budget_exhausted with the cause
// hidden behind a generic acceptance_failed. `check_acceptance_command_syntax`
// is the intake fence that rejects the unwinnable brief instead.

#[test]
fn malformed_acceptance_unbalanced_quote_is_rejected() {
    // The exact #1626 reproducer: an unterminated quoted string.
    let err = check_acceptance_command_syntax("echo \"unterminated")
        .expect_err("an unbalanced quote must be rejected, not accepted");
    assert!(
        err.contains("payload.acceptance is not a valid shell command"),
        "reject detail names the offending field, got: {err}"
    );
    assert!(
        err.contains("echo \"unterminated"),
        "reject detail echoes the offending command for the captain, got: {err}"
    );
}

#[test]
fn malformed_acceptance_unbalanced_paren_is_rejected() {
    assert!(
        check_acceptance_command_syntax("cargo test && (echo hi").is_err(),
        "an unbalanced subshell paren is a shell syntax error and must be rejected"
    );
}

#[test]
fn well_formed_acceptance_command_passes() {
    // The default and the common overrides must pass — `sh -n` checks SYNTAX,
    // not command existence, so a `cargo` line passes even where cargo is absent.
    for cmd in [
        "cargo test --workspace",
        "cargo clippy --workspace --all-targets -- -D warnings && cargo test -p orchestrator-types",
        "bash scripts/arch-check.sh",
    ] {
        assert!(
            check_acceptance_command_syntax(cmd).is_ok(),
            "well-formed acceptance command must pass: {cmd}"
        );
    }
}

#[test]
fn empty_acceptance_command_passes() {
    // Empty → the reviewer falls back to its default; intake does not reject.
    assert!(check_acceptance_command_syntax("").is_ok());
    assert!(check_acceptance_command_syntax("   ").is_ok());
}

// --- resolve_budget_size unit tests (pure, no Redis, no async) ---

#[test]
fn resolve_budget_size_s_resolves_to_1200() {
    let mut brief = build_brief(None);
    brief.budget.size = Some(BudgetSize::S);
    resolve_budget_size(&mut brief);
    assert_eq!(brief.budget.max_wall_seconds, Some(1200));
    assert!(
        brief.budget.size.is_none(),
        "size must be cleared after resolution"
    );
    assert!(brief.budget.size_rationale.is_none());
}

#[test]
fn resolve_budget_size_m_resolves_to_2400() {
    let mut brief = build_brief(None);
    brief.budget.size = Some(BudgetSize::M);
    resolve_budget_size(&mut brief);
    assert_eq!(brief.budget.max_wall_seconds, Some(2400));
    assert!(
        brief.budget.size.is_none(),
        "size must be cleared after resolution"
    );
}

#[test]
fn resolve_budget_size_l_resolves_to_3600_and_clears_rationale() {
    let mut brief = build_brief(None);
    brief.budget.size = Some(BudgetSize::L);
    brief.budget.size_rationale = Some("cross-crate refactor too wide to split".into());
    resolve_budget_size(&mut brief);
    assert_eq!(brief.budget.max_wall_seconds, Some(3600));
    assert!(
        brief.budget.size.is_none(),
        "size must be cleared after resolution"
    );
    assert!(
        brief.budget.size_rationale.is_none(),
        "size_rationale must be consumed at resolution — downstream sees max_wall_seconds only"
    );
}

#[test]
fn resolve_budget_size_none_is_noop() {
    let mut brief = build_brief(None);
    brief.budget.max_wall_seconds = Some(2700);
    resolve_budget_size(&mut brief);
    assert_eq!(
        brief.budget.max_wall_seconds,
        Some(2700),
        "absent size → max_wall_seconds must not be modified; reaper's DEFAULT_WALL_CLOCK_SECONDS fallback applies unchanged"
    );
    assert!(brief.budget.size.is_none());
}

// --- IntakeError Display: gate 1c error messages reference the spec section ---

#[test]
fn budget_size_with_explicit_seconds_error_names_both_fields_and_spec() {
    let msg = IntakeError::BudgetSizeWithExplicitSeconds.to_string();
    assert!(
        msg.contains("budget.size") && msg.contains("max_wall_seconds"),
        "error must name both mutually-exclusive fields, got: {msg}"
    );
    assert!(
        msg.contains("BudgetSize"),
        "error must cite the spec section (briefing.md ## BudgetSize), got: {msg}"
    );
}

#[test]
fn budget_size_l_missing_rationale_error_names_l_guardrail_and_spec() {
    let msg = IntakeError::BudgetSizeLMissingRationale.to_string();
    assert!(
        msg.contains("size_rationale") || msg.contains("rationale"),
        "error must mention size_rationale, got: {msg}"
    );
    assert!(
        msg.contains("BudgetSize"),
        "error must cite the spec section (briefing.md ## BudgetSize), got: {msg}"
    );
}
