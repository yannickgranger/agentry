//! Behaviour of the render seam — `provisioning::render` (RFC-declarative-workloads §6).
//! See specs/concepts/provisioning.md ## ContainerSpec (the render seam).

use orchestrator_types::{AgentRole, Brief, VersionedRef};
use provisioning::render;
use provisioning_model::workload::{Completion, EnvValue, OnFailure};
use provisioning_model::{VolumeSource, Workload};

/// A coder role declaring a ra-query sidecar, a `:rw` workspace mount, and two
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
        "sidecars": [
            {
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

    // Unit identity is the brief id paired with the role name.
    assert_eq!(b.name, format!("{}-coder-rust", brief.id.0));

    // Primary container: the role's image, the workspace mount, and passthru as
    // `From` references the backend resolves (never literal values — render is pure).
    assert_eq!(b.container.image().name(), "debian:12-slim");
    assert!(
        b.container.command().is_empty(),
        "entrypoint delivery is backend realisation, not a declared command"
    );
    assert_eq!(b.container.env().len(), 2);
    assert_eq!(b.container.env()[0].key, "XAI_API_KEY");
    assert_eq!(
        b.container.env()[0].value,
        EnvValue::From("XAI_API_KEY".to_string())
    );
    assert_eq!(
        b.container.env()[1].value,
        EnvValue::From("AGENTRY_REDIS__URL".to_string())
    );
    assert_eq!(b.container.volume_mounts().len(), 1);
    assert_eq!(b.container.volume_mounts()[0].volume, "workspace");
    assert_eq!(b.container.volume_mounts()[0].path, "/workspace");
    assert!(!b.container.volume_mounts()[0].readonly);

    // The declared sidecar became a co-scheduled member, distinct from the primary.
    assert_eq!(b.sidecars.len(), 1);
    assert_eq!(b.sidecars[0].image().name(), "docker.io/library/rust:1.96");
    assert_eq!(b.sidecars[0].ports(), &[9000]);

    // The resolved workspace source became the named `workspace` volume.
    assert_eq!(b.volumes.len(), 1);
    assert_eq!(b.volumes[0].name, "workspace");
    assert!(matches!(
        b.volumes[0].source,
        VolumeSource::GitClone { ref sha, .. } if sha == "deadbeef"
    ));

    // Completion is the primary's; the sidecar is excluded.
    assert_eq!(b.completion, Completion::AllSucceed);
    assert_eq!(b.on_failure, OnFailure::Fail);
}

#[test]
fn render_without_workspace_declares_no_volume_or_mount() {
    // A role with no workspace mount and no sidecar, dispatched with no workspace
    // source, yields a bare primary: no volume, no mount, no sidecar.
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

    assert!(b.volumes.is_empty());
    assert!(b.container.volume_mounts().is_empty());
    assert!(b.container.env().is_empty());
    assert!(b.sidecars.is_empty());
}
