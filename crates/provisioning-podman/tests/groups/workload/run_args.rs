//! `container_run_args`: the declared-`ContainerSpec` → `podman run` argv realisation
//! (RFC-declarative-workloads §6/§8), now owned by the podman adapter behind the
//! `Executor` port. A `tokio::process::Command` has no argv introspection, so the
//! live spawn's faithfulness can only be asserted on this returned `Vec`.
//! See specs/concepts/provisioning.md ## ContainerSpec.

use provisioning_model::{
    workload::{DeclaredContainerSpec, EnvEntry, EnvValue},
    ContainerSpec, ImageRef,
};
use provisioning_podman::container_run_args;

// The declared ra-query member realises to the EXACT podman argv it spawns. The argv
// carries the two rootless-podman-on-Fedora load-bearing flags (`--security-opt
// label=disable` for the host-owned `:ro` workspace; `-p 127.0.0.1::<port>`, the
// empty-host-port ephemeral form podman requires — `:0:` is rejected outright), the
// reaper `--label agentry.brief=<id>`, and NO `--rm` (#2039: diagnostics survive exit
// for the readiness loop + reaper). The realised, non-declared pieces (the container
// name, the resolved `-v` bind specs) are passed in; the declared image / command /
// ports come off the spec.
#[test]
fn container_run_args_realises_the_declared_ra_query_member() {
    let spec = ContainerSpec::from_declared(DeclaredContainerSpec {
        name: "ra-query".to_string(),
        image: ImageRef::from("agentry-ra-query"),
        command: [
            "ra-query",
            "mcp",
            "--transport",
            "http",
            "--workspace",
            "/workspace",
            "--bind",
            "0.0.0.0:9000",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect(),
        env: Vec::new(),
        volume_mounts: Vec::new(),
        ports: vec![9000],
        container_probes: Vec::new(),
        resources: None,
    });
    let args = container_run_args(
        &spec,
        "agentry-mbr-brf_x-0",
        "agentry.brief=brf_x",
        &["/ws:/workspace:ro".to_string()],
    );
    let expected: Vec<String> = [
        "run",
        "-d",
        "--network=agentry-net",
        "--security-opt",
        "label=disable",
        "--name",
        "agentry-mbr-brf_x-0",
        "--label",
        "agentry.brief=brf_x",
        "-p",
        "127.0.0.1::9000",
        "-v",
        "/ws:/workspace:ro",
        "agentry-ra-query",
        "ra-query",
        "mcp",
        "--transport",
        "http",
        "--workspace",
        "/workspace",
        "--bind",
        "0.0.0.0:9000",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();
    assert_eq!(
        args, expected,
        "the declared ra-query member realises to this exact podman argv"
    );
    assert!(!args.iter().any(|a| a == "--rm"), "no --rm: {args:?}");
}

// The env arm the ra-query case (no env) does not exercise: an `EnvValue::Value`
// literal realises as `-e KEY=val`; an `EnvValue::From` reference realises as the
// inherit form `-e KEY` (podman passes the host var of that name) — the realisation
// of a render-resolved passthru binding, since `render` emits passthru env as `From`.
#[test]
fn container_run_args_realises_env_value_and_from() {
    let spec = ContainerSpec::from_declared(DeclaredContainerSpec {
        name: "m".to_string(),
        image: ImageRef::from("img:1"),
        command: Vec::new(),
        env: vec![
            EnvEntry {
                key: "LIT".to_string(),
                value: EnvValue::Value("v".to_string()),
            },
            EnvEntry {
                key: "PASSTHRU".to_string(),
                value: EnvValue::From("PASSTHRU".to_string()),
            },
        ],
        volume_mounts: Vec::new(),
        ports: Vec::new(),
        container_probes: Vec::new(),
        resources: None,
    });
    let args = container_run_args(&spec, "c", "agentry.brief=brf_x", &[]);
    assert!(
        args.windows(2).any(|w| w[0] == "-e" && w[1] == "LIT=v"),
        "a Value env entry realises as -e KEY=val: {args:?}"
    );
    assert!(
        args.windows(2).any(|w| w[0] == "-e" && w[1] == "PASSTHRU"),
        "a From env entry realises as the bare-inherit -e KEY form: {args:?}"
    );
}
