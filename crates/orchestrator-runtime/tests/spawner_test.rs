//! Public-surface smoke tests for the spawner.
//!
//! The bulk of `spawner.rs`'s prior unit tests exercised private helpers
//! (`compute_verdict`, `bootstrap_command`, `effective_binaries`,
//! `coder_tool_mount_*`, `preflight_transcripts_mount`, `brief_env_args`,
//! `PodmanSpawner::container_name`). The migration recipe forbids
//! promoting their visibility, so those tests are dropped — the behaviour
//! they covered is exercised end-to-end by the daemon integration tests.
//!
//! The forge TLS bypass is exercised here against the peer-visibility helper
//! `tls_bypass_env_args`: the arch ban on inline `#[cfg(test)]` items in `src/`
//! forces it to be promoted to `pub` and tested from this file. The helper is
//! driven by the resolved `forge_tls_insecure` bool (`cfg.forge.tls_insecure`)
//! — the spawner is a script and holds NO forge identity. Asserting the actual
//! `cmd.arg(...)` sequence on `tokio::process::Command` is not feasible (no
//! introspection API), so the test surface is the env-args helper; the
//! call-site in `run_agent` is a one-liner over its return value.

use orchestrator_infra::Error;
use orchestrator_runtime::spawner::{
    container_name, container_redis_endpoint, container_run_args, declared_sidecar_name,
    declared_sidecar_url, http_mcp_ready, kill, point_remote_mcp_at, preflight_transcripts_mount,
    recon_pass_env_arg, rewrite_loopback_meili_url, rewrite_loopback_redis_url, role_redis_env_arg,
    tls_bypass_env_args, workspace_path, PodmanSpawner,
};
use orchestrator_types::{
    AgentRole, BriefId, McpServer, PackageManager, PermitScope, RoleName, ToolAllowlist,
};
use provisioning_model::{
    workload::{DeclaredContainerSpec, EnvEntry, EnvValue},
    ContainerSpec, ImageRef,
};
use std::sync::Mutex;

// `container_redis_endpoint` reads the global `AGENTRY_REDIS__URL` env
// var; the tests below mutate it. Process-wide env state is shared
// across all tests in the binary, so the four cases must run serially
// to avoid races regardless of cargo's default parallel scheduling.
static REDIS_ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn podman_spawner_constructs() {
    let _ = PodmanSpawner::new();
}

#[test]
fn agentry_prefixed_agent_naming() {
    assert_eq!(
        container_name("agt_demo"),
        "agentry-agt_demo",
        "INV-spawner-canonical-container-name: agentry- prefix must be applied"
    );
    assert_eq!(
        container_name("agt_7f3"),
        "agentry-agt_7f3",
        "INV-spawner-canonical-container-name: agentry- prefix must be applied"
    );
}

#[test]
fn workspace_path_returns_none_for_unregistered_brief() {
    let bid = BriefId("brf_does_not_exist".into());
    assert!(workspace_path(&bid).is_none());
}

#[tokio::test]
async fn kill_returns_not_found_for_unregistered_brief() {
    let bid = BriefId("brf_kill_unregistered".into());
    let err = kill(&bid).await.expect_err("must error");
    match err {
        Error::NotFound { kind, key } => {
            assert_eq!(kind, "running container");
            assert_eq!(key, "brf_kill_unregistered");
        }
        other => panic!("expected Error::NotFound, got {other:?}"),
    }
}

#[test]
fn tls_insecure_forge_injects_both_bypass_env_vars() {
    let args = tls_bypass_env_args(true);
    assert!(
        args.iter().any(|a| a == "GIT_SSL_NO_VERIFY=1"),
        "expected GIT_SSL_NO_VERIFY=1, got {args:?}",
    );
    assert!(
        args.iter()
            .any(|a| a == "CARGO_NET_GIT_FETCH_WITH_CLI=true"),
        "expected CARGO_NET_GIT_FETCH_WITH_CLI=true, got {args:?}",
    );
    assert_eq!(args.len(), 2, "exactly the two bypass vars, got {args:?}");
}

#[test]
fn secure_forge_injects_nothing() {
    assert!(
        tls_bypass_env_args(false).is_empty(),
        "a forge with valid TLS must get no bypass env",
    );
}

/// REGRESSION FENCE for the #506/#588 leak: the TLS bypass is driven SOLELY by
/// the resolved `forge_tls_insecure` config bool — it does NOT read any
/// per-brief `forge_host`, and the spawner contains no forge-name match. The
/// original bug: `agency_lab_ssl_bypass_env_args` read `brief.payload.forge_host`
/// (a value the forge_host cascade resolved only into the runner bundle, never
/// back into the bypass), so a brief omitting `forge_host` — the common case,
/// relying on `cfg.forge.default_host` — silently got NO bypass and its
/// `cargo` failed fetching agency.lab git deps (`SSL certificate is invalid;
/// class=Ssl (16)`). Driving off the config bool makes that impossible: the
/// brief payload is irrelevant to whether the bypass fires.
#[test]
fn tls_bypass_is_config_driven_not_brief_driven() {
    // No brief, no forge_host, no hostname — only the config bool decides.
    assert_eq!(tls_bypass_env_args(true).len(), 2);
    assert!(tls_bypass_env_args(false).is_empty());
}

// EPIC #1499 recon-gate ACTIVATION — `recon_pass_env_arg` injects the
// `AGENTRY_RECON_PASS=1` env flag ONLY on the FSM-suppressed recon pass
// (`recon_pass == true`). The write pass and every non-recon role
// (`false`) get `None`, so no new env reaches the container and the spawn is
// byte-identical to the pre-recon path. `tokio::process::Command` exposes no
// arg-introspection API, so this pure helper is the testable seam and the
// `apply_entrypoint` call-site is a one-liner over its return value.

#[test]
fn recon_pass_env_arg_injects_on_suppressed_pass() {
    assert_eq!(recon_pass_env_arg(true), Some("AGENTRY_RECON_PASS=1"));
}

#[test]
fn recon_pass_env_arg_injects_nothing_on_write_pass() {
    assert_eq!(recon_pass_env_arg(false), None);
}

// Issue #1612 — `role_redis_env_arg` is the pure testable seam for the
// per-role redis endpoint override. When `container_redis_url` is `Some`,
// the helper returns the `AGENTRY_REDIS__URL=<url>` env-kv to inject;
// when `None`, it returns `None` so no override arg is emitted.
// Same seam pattern as `recon_pass_env_arg` above.

fn role_with_redis_url(container_redis_url: Option<String>) -> AgentRole {
    AgentRole {
        members: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName("probe".into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "alpine:3.21".into(),
        package_manager: PackageManager::Apk,
        entrypoint_script: "exit 0".into(),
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
        prebaked: false,
        extra_bootstrap: vec![],
        precondition: None,
        tool_packs: vec![],
        recon_phase: false,
        container_redis_url,
    }
}

#[test]
fn role_redis_env_arg_injects_url_when_override_set() {
    let role = role_with_redis_url(Some("redis://agentry-test-redis:6379".into()));
    assert_eq!(
        role_redis_env_arg(&role),
        Some("AGENTRY_REDIS__URL=redis://agentry-test-redis:6379".to_string())
    );
}

#[test]
fn role_redis_env_arg_returns_none_when_no_override() {
    let role = role_with_redis_url(None);
    assert_eq!(role_redis_env_arg(&role), None);
}

// RFC-declarative-workloads §6/§8 declared sidecars — the deterministic name, the
// coder-facing url, and the remote-MCP substitution are the pure testable seams of
// the declarative sidecar wiring. The arch ban on inline `#[cfg(test)]` items in
// `src/` forces the helpers `pub`; they are driven here from the peer test crate.

fn mcp_stdio(name: &str, command: &str) -> McpServer {
    McpServer {
        name: name.into(),
        command: Some(command.into()),
        args: vec![],
        env: Default::default(),
        url: None,
        always_load: None,
    }
}

fn mcp_remote(name: &str, url: &str) -> McpServer {
    McpServer {
        name: name.into(),
        command: None,
        args: vec![],
        env: Default::default(),
        url: Some(url.into()),
        always_load: Some(true),
    }
}

fn role_with_mcp(servers: Vec<McpServer>) -> AgentRole {
    AgentRole {
        profile_class: orchestrator_types::ProfileClass::Other,
        mcp_servers: servers,
        ..role_with_redis_url(None)
    }
}

#[test]
fn declared_sidecar_name_is_deterministic_and_distinct() {
    let id = BriefId("brf_x".into());
    // Per-brief + per-index, with a prefix distinct from agent containers
    // (`agentry-<agent_id>`) so the two name spaces never collide.
    assert_eq!(declared_sidecar_name(&id, 0), "agentry-sc-brf_x-0");
    assert_eq!(declared_sidecar_name(&id, 1), "agentry-sc-brf_x-1");
    assert!(!declared_sidecar_name(&id, 0).starts_with("agentry-brf_x"));
}

#[test]
fn declared_sidecar_url_carries_name_port_and_probe_path() {
    // The coder reaches the sidecar by container name on agentry-net, carrying the
    // Http probe path (`/mcp`): a bare `:9000` url 404s and the coder loses the tool.
    let url = declared_sidecar_url("agentry-sc-brf_x-0", 9000, "/mcp");
    assert_eq!(url, "http://agentry-sc-brf_x-0:9000/mcp");
}

#[test]
fn point_remote_mcp_at_rewrites_only_the_remote_entry() {
    let role = role_with_mcp(vec![
        mcp_stdio("mcp-forge", "/usr/local/bin/mcp-forge"),
        mcp_remote("ra-query", "http://ra-query-sidecar.invalid:9000"),
    ]);
    let addr = "http://agentry-sc-brf_123-0:9000/mcp";
    let pointed = point_remote_mcp_at(role, addr);

    let forge = &pointed.mcp_servers[0];
    let ra_query = &pointed.mcp_servers[1];
    // The stdio entry is untouched — command preserved, still no url.
    assert_eq!(forge.command.as_deref(), Some("/usr/local/bin/mcp-forge"));
    assert_eq!(forge.url, None);
    // The remote entry's placeholder url is replaced with the deterministic sidecar
    // address; its other fields (name, always_load) are preserved.
    assert_eq!(ra_query.url.as_deref(), Some(addr));
    assert_eq!(ra_query.name, "ra-query");
    assert_eq!(ra_query.always_load, Some(true));
}

// RFC-declarative-workloads §8 — the declared-`ContainerSpec` realisation
// (`container_run_args`) pins the EXACT podman argv the declared ra-query sidecar
// member spawns. `tokio::process::Command` has no argv introspection, so the live
// spawn's faithfulness can only be asserted on this returned `Vec`. The argv carries
// the two rootless-podman-on-Fedora load-bearing flags (`--security-opt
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
        "agentry-sc-brf_x-0",
        "brf_x",
        &["/ws:/workspace:ro".to_string()],
    );
    let expected: Vec<String> = [
        "run",
        "-d",
        "--network=agentry-net",
        "--security-opt",
        "label=disable",
        "--name",
        "agentry-sc-brf_x-0",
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
    let args = container_run_args(&spec, "c", "brf_x", &[]);
    assert!(
        args.windows(2).any(|w| w[0] == "-e" && w[1] == "LIT=v"),
        "a Value env entry realises as -e KEY=val: {args:?}"
    );
    assert!(
        args.windows(2).any(|w| w[0] == "-e" && w[1] == "PASSTHRU"),
        "a From env entry realises as the bare-inherit -e KEY form: {args:?}"
    );
}

// Issue #590 / slice B2d of #725 — `container_redis_endpoint` always
// returns the dedicated agentry-net sccache backend address
// (`agentry-sccache-redis:6379`), independent of `AGENTRY_REDIS__URL`.
// sccache is decoupled from the state redis so its blobs can never OOM
// the noeviction state store.

#[test]
fn container_redis_endpoint_ignores_127_loopback_env() {
    let _guard = REDIS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("AGENTRY_REDIS__URL", "redis://:secret@127.0.0.1:6380");
    let endpoint = container_redis_endpoint();
    std::env::remove_var("AGENTRY_REDIS__URL");
    assert_eq!(endpoint, "redis://agentry-sccache-redis:6379");
}

#[test]
fn container_redis_endpoint_ignores_localhost_env() {
    let _guard = REDIS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("AGENTRY_REDIS__URL", "redis://localhost:6380");
    let endpoint = container_redis_endpoint();
    std::env::remove_var("AGENTRY_REDIS__URL");
    assert_eq!(endpoint, "redis://agentry-sccache-redis:6379");
}

#[test]
fn container_redis_endpoint_ignores_routable_host_env() {
    let _guard = REDIS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("AGENTRY_REDIS__URL", "redis://:p@10.0.0.5:6380");
    let endpoint = container_redis_endpoint();
    std::env::remove_var("AGENTRY_REDIS__URL");
    assert_eq!(endpoint, "redis://agentry-sccache-redis:6379");
}

#[test]
fn container_redis_endpoint_constant_without_env() {
    let _guard = REDIS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::remove_var("AGENTRY_REDIS__URL");
    let endpoint = container_redis_endpoint();
    assert_eq!(endpoint, "redis://agentry-sccache-redis:6379");
}

#[test]
fn rewrite_loopback_redis_url_rewrites_127_loopback() {
    assert_eq!(
        rewrite_loopback_redis_url("redis://:pw@127.0.0.1:6380"),
        Some("redis://:pw@agentry-dev-redis:6379".to_string()),
    );
}

#[test]
fn rewrite_loopback_redis_url_rewrites_localhost() {
    assert_eq!(
        rewrite_loopback_redis_url("redis://localhost:6380"),
        Some("redis://agentry-dev-redis:6379".to_string()),
    );
}

#[test]
fn rewrite_loopback_redis_url_preserves_routable_host() {
    assert_eq!(
        rewrite_loopback_redis_url("redis://:pw@10.0.0.5:6380"),
        Some("redis://:pw@10.0.0.5:6380".to_string()),
    );
}

#[test]
fn rewrite_loopback_redis_url_returns_none_on_parse_failure() {
    assert_eq!(rewrite_loopback_redis_url("not a url"), None);
}

#[test]
fn rewrite_loopback_meili_url_rewrites_127_loopback() {
    assert_eq!(
        rewrite_loopback_meili_url("http://127.0.0.1:7700"),
        Some("http://agentry-meilisearch:7700/".to_string()),
    );
}

#[test]
fn rewrite_loopback_meili_url_rewrites_localhost() {
    assert_eq!(
        rewrite_loopback_meili_url("http://localhost:7700"),
        Some("http://agentry-meilisearch:7700/".to_string()),
    );
}

#[test]
fn rewrite_loopback_meili_url_preserves_routable_host() {
    assert_eq!(
        rewrite_loopback_meili_url("http://10.0.0.5:7700"),
        Some("http://10.0.0.5:7700/".to_string()),
    );
}

#[test]
fn rewrite_loopback_meili_url_returns_none_on_parse_failure() {
    assert_eq!(rewrite_loopback_meili_url("not a url"), None);
}

// #703 regression: roles sharing the `/transcripts` mount source probe its
// writability concurrently at spawn. The old fixed-name `.spawner-preflight`
// sentinel let two probes race — B.remove hit ENOENT (errno 2) after A.remove
// already unlinked the shared path — spuriously aborting a role with a
// "not writable" error. The unique-temp-file probe gives each call a distinct
// random name, so all concurrent probes on the same source must succeed.
#[test]
fn preflight_transcripts_mount_is_concurrency_safe_on_shared_source() {
    let dir = tempfile::tempdir().expect("create shared source dir");
    let source = std::sync::Arc::new(dir.path().to_str().expect("utf8 path").to_string());

    let handles: Vec<_> = (0..8)
        .map(|i| {
            let source = std::sync::Arc::clone(&source);
            std::thread::spawn(move || {
                let brief_id = BriefId(format!("brf_703_concurrent_{i}"));
                let role_name = format!("reviewer-role-{i}");
                preflight_transcripts_mount(&brief_id, &role_name, &source)
            })
        })
        .collect();

    for handle in handles {
        let result = handle.join().expect("probe thread panicked");
        assert!(
            result.is_ok(),
            "concurrent preflight probe on shared source must succeed: {result:?}",
        );
    }
}

// ── declared sidecar MCP readiness fence (#2009 followup) ───────────────────
//
// The readiness probe must validate the EXACT probe path over HTTP. The defect this
// pins: a bare `http://<sidecar>:9000` url makes the coder's MCP client POST to `/`
// → HTTP 404 → the server never initialises → the coder silently loses every
// ra-query tool and degrades to grep, while a TCP-only readiness probe false-greens
// the sidecar. `declared_sidecar_url` carries the probe path (asserted above); the
// readiness probe POSTs an MCP `initialize` to it and requires a non-error response.

#[tokio::test]
async fn http_mcp_ready_rejects_404_path_mismatch_accepts_served_mcp() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    // Only `/mcp` is served — every other path returns wiremock's default 404,
    // exactly mirroring the bare-`:9000` url the defect produced.
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "protocolVersion": "2024-11-05" }
        })))
        .mount(&server)
        .await;
    let client = reqwest::Client::builder()
        .build()
        .expect("readiness client");

    let served = http_mcp_ready(&client, &format!("{}/mcp", server.uri())).await;
    assert!(
        served.is_ok(),
        "a served /mcp endpoint must be ready: {served:?}"
    );

    let mismatch = http_mcp_ready(&client, &server.uri()).await; // bare root → 404
    let why = mismatch.expect_err(
        "a 404 path mismatch must NOT be ready (a TCP connect would have false-greened it)",
    );
    assert!(
        why.contains("404"),
        "readiness failure must name the 404 cause: {why}"
    );
}
