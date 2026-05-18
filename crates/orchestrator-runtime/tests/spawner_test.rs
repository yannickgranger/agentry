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

use orchestrator_runtime::spawner::{
    agency_lab_ssl_bypass_env_args, container_redis_endpoint, forge_host_is_agency_lab, kill,
    rewrite_loopback_redis_url, workspace_path, PodmanSpawner,
};
use orchestrator_runtime::Error;
use orchestrator_types::{Brief, BriefId, VersionedRef};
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

// Issue #590 — `container_redis_endpoint` translates loopback hosts
// (127.0.0.1, localhost) in `AGENTRY_REDIS__URL` to
// `host.containers.internal` so containers on the agentry-net bridge
// reach the host redis. Routable hosts pass through unchanged; missing
// or unparseable env falls back to the legacy literal.

#[test]
fn container_redis_endpoint_translates_127_loopback() {
    let _guard = REDIS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("AGENTRY_REDIS__URL", "redis://:secret@127.0.0.1:6380");
    let endpoint = container_redis_endpoint();
    std::env::remove_var("AGENTRY_REDIS__URL");
    assert_eq!(endpoint, "redis://:secret@host.containers.internal:6380");
}

#[test]
fn container_redis_endpoint_translates_localhost_loopback() {
    let _guard = REDIS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("AGENTRY_REDIS__URL", "redis://localhost:6380");
    let endpoint = container_redis_endpoint();
    std::env::remove_var("AGENTRY_REDIS__URL");
    assert_eq!(endpoint, "redis://host.containers.internal:6380");
}

#[test]
fn container_redis_endpoint_preserves_routable_host() {
    let _guard = REDIS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("AGENTRY_REDIS__URL", "redis://:p@10.0.0.5:6380");
    let endpoint = container_redis_endpoint();
    std::env::remove_var("AGENTRY_REDIS__URL");
    assert_eq!(endpoint, "redis://:p@10.0.0.5:6380");
}

#[test]
fn container_redis_endpoint_falls_back_on_missing_env() {
    let _guard = REDIS_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::remove_var("AGENTRY_REDIS__URL");
    let endpoint = container_redis_endpoint();
    assert_eq!(endpoint, "redis://agentry-sccache-redis:6379");
}

#[test]
fn rewrite_loopback_redis_url_rewrites_127_loopback() {
    assert_eq!(
        rewrite_loopback_redis_url("redis://:pw@127.0.0.1:6380"),
        Some("redis://:pw@host.containers.internal:6380".to_string()),
    );
}

#[test]
fn rewrite_loopback_redis_url_rewrites_localhost() {
    assert_eq!(
        rewrite_loopback_redis_url("redis://localhost:6380"),
        Some("redis://host.containers.internal:6380".to_string()),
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
