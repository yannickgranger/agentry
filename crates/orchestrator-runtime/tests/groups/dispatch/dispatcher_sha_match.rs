//! Slice C of EPIC #635 — peer tests for the pre-spawn SHA freshness fence.
//!
//! Exercises `spawner::check_container_sha_freshness`, the dispatcher
//! pre-spawn check that compares the daemon's `BuildProvenance` marker
//! against the role-runner binary's `--version` output and refuses on
//! mismatch.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so
//! the workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Each test pins itself to a dedicated Redis DB index so
//! all three may run in parallel without colliding on `MARKER_KEY`.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test dispatcher_sha_match_test -- --ignored`.

use orchestrator_infra::redis_io::connect;
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::spawner::check_container_sha_freshness;
use orchestrator_types::lifecycle::Reason;
use orchestrator_types::{
    AgentRole, BuildProvenance, MountSpec, PackageManager, PermitScope, RoleName, SubstrateClass,
    ToolAllowlist, MARKER_KEY,
};
use redis::AsyncCommands;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn base_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn url_for_db(base: &str, db: u8) -> String {
    let trimmed = base.trim_end_matches('/');
    let stripped = trimmed
        .rsplit_once('/')
        .filter(|(_, tail)| tail.chars().all(|c| c.is_ascii_digit()) && !tail.is_empty())
        .map_or(trimmed, |(head, _)| head);
    format!("{stripped}/{db}")
}

async fn flushdb(conn: &mut redis::aio::ConnectionManager) {
    let _: redis::Value = redis::cmd("FLUSHDB")
        .query_async(conn)
        .await
        .expect("FLUSHDB");
}

fn write_runner_mock(dir: &Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    let script = format!("#!/bin/sh\ncat <<'EOF'\n{body}\nEOF\n");
    std::fs::write(&path, script).expect("write mock script");
    let mut perms = std::fs::metadata(&path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).expect("chmod +x mock script");
    path.to_string_lossy().into_owned()
}

fn role_with_runner_mount(role_name: &str, runner_host_path: &str) -> AgentRole {
    AgentRole {
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName(role_name.into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "alpine:3.21".into(),
        substrate_class: SubstrateClass::Podman,
        package_manager: PackageManager::Apk,
        entrypoint_script: "exec /usr/local/bin/test-mock-runner".into(),
        exitpoint_script: None,
        binaries: vec![],
        mcp_servers: vec![],
        tool_allowlist: ToolAllowlist::default(),
        allowed_tools: None,
        permit_scope: PermitScope::default(),
        passthru_env: vec![],
        mounts: vec![MountSpec {
            source: runner_host_path.into(),
            target: "/usr/local/bin/test-mock-runner".into(),
            readonly: true,
        }],
        workspace_mount: None,
        sccache: false,
        extra_bootstrap: vec![],
        precondition: None,
        tool_packs: vec![],
        recon_phase: false,
        container_redis_url: None,
    }
}

fn provenance_json(sha: &str) -> String {
    serde_json::to_string(&BuildProvenance {
        sha: sha.into(),
        built_at: "2026-05-18T00:00:00Z".into(),
        version: "0.1.0".into(),
    })
    .expect("serialize provenance")
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn spawn_proceeds_when_shas_match() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 7);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let marker = provenance_json("abc123");
    let _: () = conn
        .set(MARKER_KEY, marker.as_str())
        .await
        .expect("SET marker");

    let tmp = tempfile::tempdir().expect("tempdir");
    let runner = write_runner_mock(tmp.path(), "runner-mock.sh", &provenance_json("abc123"));
    let role = role_with_runner_mount("coder-test-agentry", &runner);

    let result = check_container_sha_freshness(&role, &mut conn).await;
    assert!(
        result.is_none(),
        "matching SHAs must allow the spawn to proceed; got {result:?}"
    );
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn spawn_refuses_when_shas_mismatch() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 8);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let marker = provenance_json("abc123");
    let _: () = conn
        .set(MARKER_KEY, marker.as_str())
        .await
        .expect("SET marker");

    let tmp = tempfile::tempdir().expect("tempdir");
    let runner = write_runner_mock(
        tmp.path(),
        "runner-mock.sh",
        &provenance_json("different_sha"),
    );
    let role = role_with_runner_mount("coder-test-agentry", &runner);

    let result = check_container_sha_freshness(&role, &mut conn).await;
    match result {
        Some(Reason::ContainerSHAStaleness {
            daemon_sha,
            runner_sha,
        }) => {
            assert_eq!(daemon_sha, "abc123", "daemon_sha must come from marker");
            assert_eq!(
                runner_sha, "different_sha",
                "runner_sha must come from --version output"
            );
        }
        other => panic!("expected ContainerSHAStaleness, got {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn spawn_proceeds_when_marker_missing() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 9);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;
    let _: () = conn.del(MARKER_KEY).await.expect("DEL marker");

    let tmp = tempfile::tempdir().expect("tempdir");
    let runner = write_runner_mock(tmp.path(), "runner-mock.sh", &provenance_json("abc123"));
    let role = role_with_runner_mount("coder-test-agentry", &runner);

    let result = check_container_sha_freshness(&role, &mut conn).await;
    assert!(
        result.is_none(),
        "missing marker must degrade gracefully and let the spawn proceed; got {result:?}"
    );
}
