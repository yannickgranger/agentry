//! Behaviour of the render seam — `provisioning::render` (RFC-declarative-workloads §6).
//! See specs/concepts/provisioning.md ## ContainerSpec (the render seam).

use orchestrator_types::{AgentRole, Brief, VersionedRef};
use provisioning::render;
use provisioning_model::workload::{Completion, EnvValue, OnFailure};
use provisioning_model::{VolumeSource, Workload};

/// A coder role declaring a ra-query non-primary member, a `:rw` workspace mount, and two
/// passthru env vars — the shape `render` substitutes into a `Batch`.
fn coder_role() -> AgentRole {
    let json = r##"{
        "name": "coder-rust",
        "version": 3,
        "model": "claude-opus-4-8",
        "system_prompt": null,
        "image": "debian:12-slim",
        "package_manager": "apt",
        "entrypoint_script": "#!/usr/bin/env bash\nexit 0\n",
        "passthru_env": ["XAI_API_KEY", "AGENTRY_REDIS__URL"],
        "workspace_mount": {"container_path": "/workspace", "readonly": false},
        "members": [
            {
                "name": "ra-query",
                "image": "docker.io/library/rust:1.96",
                "command": ["ra-query", "mcp"],
                "volume_mounts": [{"volume": "workspace", "path": "/workspace", "readonly": true}],
                "ports": [9000],
                "container_probes": [{"http": {"path": "/mcp", "timeout_secs": 5, "retries": 10}}]
            }
        ]
    }"##;
    serde_json::from_str(json).expect("role deserialises")
}

fn brief() -> Brief {
    Brief::new(
        "test",
        VersionedRef::new("agentry-self-host-v0", 1),
        serde_json::json!({}),
    )
}

#[test]
fn render_substitutes_declared_sidecars_workspace_and_passthru() {
    let role = coder_role();
    let brief = brief();
    let workspace = VolumeSource::GitClone {
        target_repo: "yg/agentry".to_string(),
        sha: "deadbeef".to_string(),
        branch: "develop".to_string(),
    };

    let Workload::Batch(b) = render(&role, &brief, Some(workspace)) else {
        panic!("render produces a Batch");
    };

    // Unit identity is the brief id paired with the role name; the primary is the role.
    assert_eq!(b.name(), format!("{}-coder-rust", brief.id.0).as_str());
    assert_eq!(b.primary(), "coder-rust");

    // Primary member: the role's image, the workspace mount, and passthru as
    // `From` references the backend resolves (never literal values — render is pure).
    let primary = b.primary_member().expect("primary member present");
    assert_eq!(primary.name(), "coder-rust");
    assert_eq!(primary.image().name(), "debian:12-slim");
    assert!(
        primary.command().is_empty(),
        "entrypoint delivery is backend realisation, not a declared command"
    );
    assert_eq!(primary.env().len(), 2);
    assert_eq!(primary.env()[0].key, "XAI_API_KEY");
    assert_eq!(
        primary.env()[0].value,
        EnvValue::From("XAI_API_KEY".to_string())
    );
    assert_eq!(
        primary.env()[1].value,
        EnvValue::From("AGENTRY_REDIS__URL".to_string())
    );
    assert_eq!(primary.volume_mounts().len(), 1);
    assert_eq!(primary.volume_mounts()[0].volume, "workspace");
    assert_eq!(primary.volume_mounts()[0].path, "/workspace");
    assert!(!primary.volume_mounts()[0].readonly);

    // The declared member became a co-scheduled non-primary member, distinct from the primary.
    let non_primary: Vec<_> = b
        .members()
        .iter()
        .filter(|m| m.name() != b.primary())
        .collect();
    assert_eq!(non_primary.len(), 1);
    assert_eq!(non_primary[0].name(), "ra-query");
    assert_eq!(non_primary[0].image().name(), "docker.io/library/rust:1.96");
    assert_eq!(non_primary[0].ports(), &[9000]);

    // The resolved workspace source became the named `workspace` volume.
    assert_eq!(b.volumes().len(), 1);
    assert_eq!(b.volumes()[0].name, "workspace");
    assert!(matches!(
        b.volumes()[0].source,
        VolumeSource::GitClone { ref sha, .. } if sha == "deadbeef"
    ));

    // Completion is the primary's; the non-primary member is excluded.
    assert_eq!(b.completion(), Completion::AllSucceed);
    assert_eq!(b.on_failure(), OnFailure::Fail);
}

#[test]
fn render_without_workspace_declares_no_volume_or_mount() {
    // A role with no workspace mount and no non-primary member, dispatched with no
    // workspace source, yields a bare primary: no volume, no mount, one member.
    let json = r##"{
        "name": "speaker",
        "version": 1,
        "model": null,
        "system_prompt": null,
        "image": "alpine:3.21",
        "package_manager": "apk",
        "entrypoint_script": "#!/usr/bin/env bash\nexit 0\n"
    }"##;
    let role: AgentRole = serde_json::from_str(json).expect("role deserialises");

    let Workload::Batch(b) = render(&role, &brief(), None) else {
        panic!("render produces a Batch");
    };

    let primary = b.primary_member().expect("primary member present");
    assert!(b.volumes().is_empty());
    assert!(primary.volume_mounts().is_empty());
    assert!(primary.env().is_empty());
    // Only the primary member — no co-scheduled members.
    assert_eq!(b.members().len(), 1);
    assert_eq!(b.primary(), "speaker");
}
