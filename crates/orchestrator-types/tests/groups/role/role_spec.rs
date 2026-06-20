use orchestrator_types::{
    now, Brief, BriefId, Locality, PermitScope, ResourceClass, RoleName, RoleRef, RoleSpec,
    RoutedMessage, RunHandle, RunOutcome, TeamContext, ToolAllowlist, Verdict, VerdictKind,
    VersionedRef, WorkPermit,
};
use serde_json::json;

fn sample_permit() -> WorkPermit {
    WorkPermit {
        permit_id: "prm_test".into(),
        agent_id: "agt_1".into(),
        role: RoleName("coder-rust".into()),
        brief: BriefId("brf_1".into()),
        tool_allowlist: ToolAllowlist(vec!["read".into(), "edit".into()]),
        allowed_tools: None,
        permit_scope: PermitScope(vec!["fs:read:/workspace/**".into()]),
        max_tokens: Some(500_000),
        max_wall_seconds: Some(3600),
        max_usd: Some(5.0),
        expires_at: now() + chrono::Duration::hours(1),
        issued_at: now(),
        signature: None,
    }
}

fn sample_role_spec() -> RoleSpec {
    RoleSpec {
        brief: Brief::new(
            "tests",
            VersionedRef::new("topology", 1),
            json!({ "msg": "hello" }),
        ),
        role_kind: RoleRef {
            name: RoleName("coder-rust".into()),
            version: 1,
        },
        permit: sample_permit(),
        resource_class: ResourceClass::Bulk,
        locality: Locality::Trusted,
        team_context: TeamContext::default(),
        profile: None,
        workspace_source: None,
        default_forge_host: None,
        forge_tls_insecure: false,
        default_cluster_window_seconds: 604_800,
    }
}

#[test]
fn role_spec_constructs_from_orchestrator_types_only() {
    // R4 compiler guard: this compiles ONLY because RoleSpec is self-contained
    // in the domain crate. A future field pulling in an
    // orchestrator_runtime::executor::* type would fail to compile here, because
    // this test crate cannot depend on orchestrator-runtime (a dependency cycle).
    // The successful construction IS the assertion.
    let spec = sample_role_spec();
    assert_eq!(
        spec.role_kind,
        RoleRef {
            name: RoleName("coder-rust".into()),
            version: 1,
        }
    );
    assert_eq!(spec.resource_class, ResourceClass::Bulk);
    assert_eq!(spec.locality, Locality::Trusted);
}

#[test]
fn run_handle_roundtrips_json() {
    // RFC R2: the handle is serializable for daemon-restart reattach.
    let h = RunHandle {
        brief_id: BriefId("brf_1".into()),
        agent_id: "agt_1".into(),
        container_name: "agentry-agt_1".into(),
    };
    let s = serde_json::to_string(&h).expect("serialize");
    let back: RunHandle = serde_json::from_str(&s).expect("deserialize");
    assert_eq!(h, back);
}

#[test]
fn role_spec_roundtrips_json() {
    let spec = sample_role_spec();
    let s = serde_json::to_string(&spec).expect("serialize");
    let back: RoleSpec = serde_json::from_str(&s).expect("deserialize");
    assert_eq!(spec.brief, back.brief);
    assert_eq!(spec.role_kind, back.role_kind);
    assert_eq!(spec.permit, back.permit);
    assert_eq!(spec.resource_class, back.resource_class);
    assert_eq!(spec.locality, back.locality);
}

#[test]
fn run_outcome_roundtrips_json() {
    let outcome = RunOutcome {
        handle: RunHandle {
            brief_id: BriefId("brf_1".into()),
            agent_id: "agt_1".into(),
            container_name: "agentry-agt_1".into(),
        },
        verdict: Verdict::new(BriefId("brf_1".into()), VerdictKind::Shipped),
    };
    let s = serde_json::to_string(&outcome).expect("serialize");
    let back: RunOutcome = serde_json::from_str(&s).expect("deserialize");
    assert_eq!(outcome.handle, back.handle);
    assert_eq!(outcome.verdict, back.verdict);
}

#[test]
fn team_context_roundtrips_json() {
    // The relocated TeamContext / RoutedMessage carry their serde derives into
    // orchestrator-types: a one-message context survives a JSON round-trip.
    let tc = TeamContext {
        messages: vec![RoutedMessage {
            from: "reviewer-claude-agentry".into(),
            to: "coder-claude-agentry".into(),
            payload: json!({ "findings": [{ "severity": "blocker" }] }),
            at: now(),
        }],
    };
    let s = serde_json::to_string(&tc).expect("serialize");
    let back: TeamContext = serde_json::from_str(&s).expect("deserialize");
    assert_eq!(tc.messages.len(), back.messages.len());
    assert_eq!(tc.messages[0].from, back.messages[0].from);
    assert_eq!(tc.messages[0].to, back.messages[0].to);
    assert_eq!(tc.messages[0].payload, back.messages[0].payload);
    assert_eq!(tc.messages[0].at, back.messages[0].at);
}
