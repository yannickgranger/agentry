//! Public-surface smoke tests for the spawner.
//!
//! The bulk of `spawner.rs`'s prior unit tests exercised private helpers
//! (`compute_verdict`, `bootstrap_command`, `effective_binaries`,
//! `coder_tool_mount_*`, `preflight_transcripts_mount`, `brief_env_args`,
//! `PodmanSpawner::container_name`). The migration recipe forbids
//! promoting their visibility, so those tests are dropped — the behaviour
//! they covered is exercised end-to-end by the daemon integration tests.
//!
//! Issue #506 Option B (agency.lab SSL bypass) is exercised here against
//! the peer-visibility helpers `forge_host_is_agency_lab` and
//! `agency_lab_ssl_bypass_env_args`: the arch ban on inline `#[cfg(test)]`
//! items in `src/` forces the helpers to be promoted to `pub` and tested
//! from this file. Asserting the actual `cmd.arg(...)` sequence on
//! `tokio::process::Command` is not feasible — the type provides no
//! introspection API — so the test surface is the env-args helper, and
//! the call-site in `run_agent` is a one-liner over its return value.

use orchestrator_infra::Error;
use orchestrator_runtime::spawner::{
    agency_lab_ssl_bypass_env_args, container_name, container_redis_endpoint,
    forge_host_is_agency_lab, kill, preflight_transcripts_mount, recon_pass_env_arg,
    rewrite_loopback_meili_url, rewrite_loopback_redis_url, role_redis_env_arg, workspace_path,
    PodmanSpawner,
};
use orchestrator_types::{
    AgentRole, Brief, BriefId, PackageManager, PermitScope, RoleName, SubstrateClass,
    ToolAllowlist, VersionedRef,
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

fn brief_with_payload(payload: serde_json::Value) -> Brief {
    Brief::new(
        "test",
        VersionedRef {
            name: "topo".into(),
            version: 1,
        },
        payload,
    )
}

#[test]
fn forge_host_is_agency_lab_matches_with_and_without_port() {
    assert!(forge_host_is_agency_lab("agency.lab"));
    assert!(forge_host_is_agency_lab("agency.lab:3000"));
    assert!(forge_host_is_agency_lab("agency.lab:80"));
}

#[test]
fn forge_host_is_agency_lab_rejects_other_hosts() {
    assert!(!forge_host_is_agency_lab("github.com"));
    assert!(!forge_host_is_agency_lab("github.com:443"));
    assert!(!forge_host_is_agency_lab("agency.lab.evil.com"));
    assert!(!forge_host_is_agency_lab(""));
}

#[test]
fn agency_lab_brief_receives_ssl_bypass_env() {
    let brief = brief_with_payload(serde_json::json!({
        "target_repo": "yg/qbot-core",
        "forge_host": "agency.lab:3000",
        "base_branch": "develop",
    }));
    let args = agency_lab_ssl_bypass_env_args(&brief);
    assert!(
        args.iter().any(|a| a == "GIT_SSL_NO_VERIFY=1"),
        "expected GIT_SSL_NO_VERIFY=1, got {args:?}",
    );
    assert!(
        args.iter()
            .any(|a| a == "CARGO_NET_GIT_FETCH_WITH_CLI=true"),
        "expected CARGO_NET_GIT_FETCH_WITH_CLI=true, got {args:?}",
    );
}

#[test]
fn agency_lab_brief_without_port_still_receives_ssl_bypass_env() {
    let brief = brief_with_payload(serde_json::json!({
        "target_repo": "yg/agentry",
        "forge_host": "agency.lab",
    }));
    let args = agency_lab_ssl_bypass_env_args(&brief);
    assert_eq!(args.len(), 2);
}

#[test]
fn non_agency_forge_brief_does_not_receive_ssl_bypass_env() {
    let brief = brief_with_payload(serde_json::json!({
        "target_repo": "octocat/hello-world",
        "forge_host": "github.com",
    }));
    let args = agency_lab_ssl_bypass_env_args(&brief);
    assert!(
        args.is_empty(),
        "non-agency forge must not get SSL bypass env; got {args:?}",
    );
}

#[test]
fn missing_forge_host_does_not_receive_ssl_bypass_env() {
    let brief = brief_with_payload(serde_json::json!({
        "target_repo": "yg/agentry",
    }));
    let args = agency_lab_ssl_bypass_env_args(&brief);
    assert!(args.is_empty(), "no forge_host means no injection");
}

// EPIC #1499 recon-gate ACTIVATION — `recon_pass_env_arg` injects the
// `AGENTRY_RECON_PASS=1` env flag ONLY on the FSM-suppressed recon pass
// (`suppress_fsm_events == true`). The write pass and every non-recon role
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
        verified_anchor_kinds: vec![],
        name: RoleName("probe".into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "alpine:3.21".into(),
        substrate_class: SubstrateClass::Podman,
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
