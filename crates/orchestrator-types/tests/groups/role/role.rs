use orchestrator_types::role::{McpServer, PermitScope};
use orchestrator_types::{
    AgentRole, AllowedTools, ImageRef, PackageManager, RoleName, SubstrateClass, ToolAllowlist,
    WorkspaceMount,
};
use std::collections::BTreeMap;

#[test]
fn role_roundtrip_json() {
    let r = AgentRole {
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName("coder-rust".into()),
        version: 3,
        model: Some("claude-opus-4-7".into()),
        system_prompt: Some("You are a Rust coder. Follow the contract.".into()),
        image: "alpine:3.21".into(),
        substrate_class: SubstrateClass::Podman,
        package_manager: PackageManager::Apk,
        entrypoint_script: "#!/usr/bin/env bash\necho hello\n".into(),
        exitpoint_script: None,
        binaries: vec!["git".into(), "curl".into()],
        mcp_servers: vec![McpServer {
            name: "ra-query".into(),
            command: Some("/usr/local/bin/ra-query".into()),
            args: vec!["mcp".into()],
            env: BTreeMap::new(),
            url: None,
            always_load: None,
        }],
        tool_allowlist: ToolAllowlist(vec!["read".into(), "edit".into(), "bash:cargo".into()]),
        allowed_tools: None,
        permit_scope: PermitScope(vec![
            "fs:read:/workspace/**".into(),
            "fs:write:/workspace/**".into(),
            "net:deny:*".into(),
        ]),
        passthru_env: vec![],
        mounts: vec![],
        workspace_mount: Some(WorkspaceMount {
            container_path: "/workspace".into(),
            readonly: false,
        }),
        sccache: true,
        extra_bootstrap: vec![],
        precondition: None,
        tool_packs: vec![],
        recon_phase: false,
        container_redis_url: None,
    };
    let s = serde_json::to_string_pretty(&r).expect("ser");
    let back: AgentRole = serde_json::from_str(&s).expect("de");
    assert_eq!(r, back);
}

#[test]
fn agent_role_roundtrips_with_extra_bootstrap() {
    let r = AgentRole {
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName("coder-rust".into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "docker.io/library/rust:1.96".into(),
        substrate_class: SubstrateClass::Podman,
        package_manager: PackageManager::Apt,
        entrypoint_script: "#!/usr/bin/env bash\nexit 0\n".into(),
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
        extra_bootstrap: vec!["rustup component add rustfmt clippy".into()],
        precondition: None,
        tool_packs: vec![],
        recon_phase: false,
        container_redis_url: None,
    };
    let s = serde_json::to_string(&r).expect("ser");
    let back: AgentRole = serde_json::from_str(&s).expect("de");
    assert_eq!(r, back);
    assert_eq!(back.extra_bootstrap.len(), 1);
    assert_eq!(
        back.extra_bootstrap[0],
        "rustup component add rustfmt clippy"
    );
}

#[test]
fn agent_role_roundtrips_with_exitpoint() {
    let r = AgentRole {
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName("coder-rust".into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "docker.io/library/rust:1.96".into(),
        substrate_class: SubstrateClass::Podman,
        package_manager: PackageManager::Apt,
        entrypoint_script: "#!/usr/bin/env bash\nexit 0\n".into(),
        exitpoint_script: Some("#!/usr/bin/env bash\nemit_done shipped\n".into()),
        binaries: vec![],
        mcp_servers: vec![],
        tool_allowlist: ToolAllowlist::default(),
        allowed_tools: None,
        permit_scope: PermitScope::default(),
        passthru_env: vec![],
        mounts: vec![],
        workspace_mount: None,
        sccache: false,
        extra_bootstrap: vec![],
        precondition: None,
        tool_packs: vec![],
        recon_phase: false,
        container_redis_url: None,
    };
    let s = serde_json::to_string(&r).expect("ser");
    let back: AgentRole = serde_json::from_str(&s).expect("de");
    assert_eq!(r, back);
    assert_eq!(
        back.exitpoint_script.as_deref(),
        Some("#!/usr/bin/env bash\nemit_done shipped\n")
    );
}

#[test]
fn workspace_mount_defaults_to_none() {
    // Old role JSON without the field must still deserialize — critical
    // for already-seeded roles (echo/naughty/speaker/etc.).
    let json = r##"{
        "name": "legacy",
        "version": 1,
        "model": null,
        "system_prompt": null,
        "image": "alpine:3.21",
        "package_manager": "apk",
        "entrypoint_script": "#!/usr/bin/env bash\nexit 0\n"
    }"##;
    let r: AgentRole = serde_json::from_str(json).expect("de");
    assert!(r.workspace_mount.is_none());
}

#[test]
fn default_substrate_is_podman() {
    assert_eq!(SubstrateClass::default(), SubstrateClass::Podman);
}

#[test]
fn allowlist_contains_works() {
    let a = ToolAllowlist(vec!["read".into(), "edit".into()]);
    assert!(a.contains("read"));
    assert!(!a.contains("write"));
}

#[test]
fn allowed_tools_roundtrip_json() {
    let a = AllowedTools(vec!["Bash(cargo fmt:*)".into(), "Read".into()]);
    let s = serde_json::to_string(&a).expect("ser");
    let back: AllowedTools = serde_json::from_str(&s).expect("de");
    assert_eq!(a, back);
}

fn role_with_allowed_tools(allowed: Option<AllowedTools>) -> AgentRole {
    AgentRole {
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName("coder-rust".into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "alpine:3.21".into(),
        substrate_class: SubstrateClass::Podman,
        package_manager: PackageManager::Apk,
        entrypoint_script: "#!/usr/bin/env bash\nexit 0\n".into(),
        exitpoint_script: None,
        binaries: vec![],
        mcp_servers: vec![],
        tool_allowlist: ToolAllowlist::default(),
        allowed_tools: allowed,
        permit_scope: PermitScope::default(),
        passthru_env: vec![],
        mounts: vec![],
        workspace_mount: None,
        sccache: false,
        extra_bootstrap: vec![],
        precondition: None,
        tool_packs: vec![],
        recon_phase: false,
        container_redis_url: None,
    }
}

#[test]
fn agent_role_roundtrips_with_allowed_tools_some() {
    let r = role_with_allowed_tools(Some(AllowedTools(vec!["Read".into()])));
    let s = serde_json::to_string(&r).expect("ser");
    let back: AgentRole = serde_json::from_str(&s).expect("de");
    assert_eq!(r, back);
    assert_eq!(
        back.allowed_tools.as_ref().map(|a| a.0.as_slice()),
        Some(&["Read".to_string()][..])
    );
}

#[test]
fn agent_role_roundtrips_with_allowed_tools_none() {
    let r = role_with_allowed_tools(None);
    let s = serde_json::to_string(&r).expect("ser");
    // skip_serializing_if drops the field on the wire when None.
    assert!(!s.contains("allowed_tools"));
    let back: AgentRole = serde_json::from_str(&s).expect("de");
    assert_eq!(r, back);
    assert!(back.allowed_tools.is_none());
}

#[test]
fn agent_role_parses_declared_sidecars() {
    // The wire form an operator authors in seed/roles: a role declaring one
    // sidecar container (the ra-query sidecar shape — image, command, a workspace
    // volume mount, a port, an HTTP /mcp readiness probe). Only the no-default
    // AgentRole fields plus `sidecars` are present; every defaulted field is omitted.
    let json = r##"{
        "name": "coder-rust",
        "version": 3,
        "model": "claude-opus-4-7",
        "system_prompt": null,
        "image": "alpine:3.21",
        "package_manager": "apk",
        "entrypoint_script": "#!/usr/bin/env bash\nexit 0\n",
        "sidecars": [
            {
                "image": "docker.io/library/rust:1.96",
                "command": ["ra-query", "mcp"],
                "volume_mounts": [
                    {"volume": "workspace", "path": "/workspace", "readonly": true}
                ],
                "ports": [9000],
                "container_probes": [
                    {"http": {"path": "/mcp", "timeout_secs": 5, "retries": 10}}
                ]
            }
        ]
    }"##;
    let role: AgentRole = serde_json::from_str(json).expect("de");

    // The declared sidecar populated the field (not the default empty vec).
    assert_eq!(role.sidecars.len(), 1);
    let sc = &role.sidecars[0];
    assert_eq!(sc.image, ImageRef::from("docker.io/library/rust:1.96"));
    assert_eq!(sc.command, vec!["ra-query".to_string(), "mcp".to_string()]);
    assert_eq!(sc.ports, vec![9000u16]);
    assert_eq!(sc.volume_mounts.len(), 1);
    assert_eq!(sc.volume_mounts[0].volume, "workspace");
    assert_eq!(sc.volume_mounts[0].path, "/workspace");
    assert!(sc.volume_mounts[0].readonly);
    assert_eq!(sc.container_probes.len(), 1);

    // Round-trips losslessly through the declared wire form.
    let s = serde_json::to_string(&role).expect("ser");
    let back: AgentRole = serde_json::from_str(&s).expect("de");
    assert_eq!(role, back);
}

#[test]
fn agent_role_omits_empty_sidecars_on_wire() {
    // A role with no sidecar drops the field from the wire (skip_serializing_if),
    // and a role JSON predating the field deserializes to the empty default.
    let r = role_with_allowed_tools(None);
    assert!(r.sidecars.is_empty());
    let s = serde_json::to_string(&r).expect("ser");
    assert!(!s.contains("sidecars"));
    let back: AgentRole = serde_json::from_str(&s).expect("de");
    assert!(back.sidecars.is_empty());
}
