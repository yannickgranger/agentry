//! Regression tests for [`orchestrator_runtime::dispatch_preflight`]
//! (issue #1188 — `captain dispatch` silent-skip on unknown topology).
//!
//! Live-Redis like the rest of this crate's redis-integration suite:
//! gate on `AGENTRY_TEST_REDIS_URL` (per project rules dev Redis is at
//! `127.0.0.1:6380`) and stay `#[ignore]` so the workspace-wide
//! `cargo test` pass stays green without a Redis dependency.
//!
//! Run with:
//! `AGENTRY_TEST_REDIS_URL=redis://127.0.0.1:6380 cargo test \
//!     --package orchestrator-runtime --test dispatch_preflight_test \
//!     -- --ignored`

use orchestrator_runtime::dispatch_preflight::{verify_topology_registered, DispatchPreflight};
use orchestrator_types::VersionedRef;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::process::Command;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

/// Minimal TeamTopology JSON shaped to deserialize under
/// `TeamTopology`'s `deny_unknown_fields`. `roles` and `message_graph`
/// are empty — `team_validator::validate` would reject this at the
/// daemon, but the preflight is upstream of validator and only
/// exercises the Redis lookup + JSON parse path.
fn minimal_team_json(name: &str, version: u32) -> String {
    serde_json::json!({
        "name": name,
        "version": version,
        "roles": [],
        "message_graph": [],
        "terminal_role": { "name": "noop", "version": 1 },
    })
    .to_string()
}

async fn seed_team(conn: &mut ConnectionManager, name: &str, version: u32) {
    let key = format!("agentry:team:{name}:v{version}");
    let body = minimal_team_json(name, version);
    let _: () = conn.set(&key, body).await.expect("seed team SET");
}

async fn cleanup_team(conn: &mut ConnectionManager, name: &str, versions: &[u32]) {
    for v in versions {
        let key = format!("agentry:team:{name}:v{v}");
        let _: redis::RedisResult<()> = conn.del(&key).await;
    }
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn preflight_returns_ok_when_topology_registered() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let name = "agentry-preflight-test-A";
    cleanup_team(&mut conn, name, &[1, 2, 3]).await;
    seed_team(&mut conn, name, 1).await;

    let result = verify_topology_registered(&mut conn, &VersionedRef::new(name, 1)).await;

    cleanup_team(&mut conn, name, &[1, 2, 3]).await;
    assert_eq!(
        result,
        DispatchPreflight::Ok,
        "v1 was seeded; preflight must accept"
    );
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn preflight_lists_available_versions_when_requested_missing() {
    // This is the #1188 regression: `captain new-brief --topology
    // <name>:3` against a registry that only holds v1 must surface a
    // structured miss naming v1, NOT silently dispatch a brief the
    // daemon will silently drop.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let name = "agentry-preflight-test-B";
    cleanup_team(&mut conn, name, &[1, 2, 3]).await;
    seed_team(&mut conn, name, 1).await;

    let result = verify_topology_registered(&mut conn, &VersionedRef::new(name, 3)).await;

    cleanup_team(&mut conn, name, &[1, 2, 3]).await;
    match result {
        DispatchPreflight::MissingTopology {
            name: got_name,
            version: 3,
            available,
        } => {
            assert_eq!(got_name, name);
            assert_eq!(
                available,
                vec!["v1".to_string()],
                "preflight must enumerate registered versions for diagnostics"
            );
        }
        other => panic!("expected MissingTopology with available=[v1]; got {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn preflight_emits_empty_available_when_name_unregistered() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let name = "agentry-preflight-test-C-nonexistent";
    cleanup_team(&mut conn, name, &[1, 2, 3]).await;

    let result = verify_topology_registered(&mut conn, &VersionedRef::new(name, 1)).await;

    match result {
        DispatchPreflight::MissingTopology {
            version: 1,
            available,
            ..
        } => {
            assert!(
                available.is_empty(),
                "no team registered under this name; available must be empty (got {available:?})"
            );
        }
        other => panic!("expected MissingTopology with empty available; got {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn preflight_lists_multiple_versions_sorted_when_registry_grows() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let name = "agentry-preflight-test-D";
    cleanup_team(&mut conn, name, &[1, 2, 3, 4]).await;
    // Seed out-of-order to confirm the SCAN result is sorted before
    // surfacing to the operator.
    seed_team(&mut conn, name, 3).await;
    seed_team(&mut conn, name, 1).await;
    seed_team(&mut conn, name, 2).await;

    let result = verify_topology_registered(&mut conn, &VersionedRef::new(name, 4)).await;

    cleanup_team(&mut conn, name, &[1, 2, 3, 4]).await;
    match result {
        DispatchPreflight::MissingTopology {
            version: 4,
            available,
            ..
        } => {
            assert_eq!(
                available,
                vec!["v1".to_string(), "v2".to_string(), "v3".to_string()],
                "preflight must surface registered versions in sorted order"
            );
        }
        other => panic!("expected MissingTopology; got {other:?}"),
    }
}

/// Build a syntactically valid brief JSON for the captain CLI to parse.
/// Mirrors `captain new-brief --kind bug-fix` output enough to round-trip
/// through `Brief` deserialization. The version is intentionally
/// parameterized so the smoke test can request both registered and
/// unregistered topology versions.
fn brief_json(topology_name: &str, version: u32) -> String {
    serde_json::json!({
        "id": format!("brf_preflight_smoke_{topology_name}_{version}"),
        "project": null,
        "topology": { "name": topology_name, "version": version },
        "payload": {
            "issue_number": 1188,
            "issue_title": "preflight smoke test",
            "issue_body": "CREATE foo.rs:1: dummy",
            "acceptance": "true",
            "target_repo": "yg/agentry",
            "base_branch": "develop",
            "pr_title": "test",
            "pr_body": "test"
        },
        "budget": { "max_wall_seconds": 900 },
        "escalation": "autonomous",
        "parent_brief": null,
        "submitted_by": "preflight-smoke-test",
        "submitted_at": "2026-05-26T10:00:00Z"
    })
    .to_string()
}

fn captain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_captain")
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn captain_dispatch_dry_run_exits_1_when_topology_missing() {
    // Binary-level wiring guard: the helper-level tests in this file
    // exercise `verify_topology_registered` directly. Without this test,
    // removing the `run_topology_preflight(...)` call in `cmd_dispatch`
    // would leave the preflight library alive but disconnect it from
    // the actual dispatch path, and the helper-level tests would stay
    // green. This test exercises the full `captain dispatch --dry-run`
    // exit-code + stderr surface.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let name = "agentry-preflight-smoke-bad";
    cleanup_team(&mut conn, name, &[1, 99]).await;
    seed_team(&mut conn, name, 1).await;

    let brief_path =
        std::env::temp_dir().join(format!("captain_dispatch_bad_{}.json", std::process::id()));
    std::fs::write(&brief_path, brief_json(name, 99)).expect("write brief tmpfile");

    let out = Command::new(captain_bin())
        .args(["dispatch", "--dry-run"])
        .arg(&brief_path)
        .env("AGENTRY_REDIS__URL", &url)
        .output()
        .expect("spawn captain dispatch");

    let _ = std::fs::remove_file(&brief_path);
    cleanup_team(&mut conn, name, &[1, 99]).await;

    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(
        out.status.code(),
        Some(1),
        "captain dispatch --dry-run on a missing topology must exit 1; got {:?}\nstderr:\n{stderr}",
        out.status.code(),
    );
    assert!(
        stderr.contains("REFUSING"),
        "stderr must contain the REFUSING diagnostic for #1188; got:\n{stderr}"
    );
    assert!(
        stderr.contains(&format!("{name}:v99")),
        "stderr must name the missing (name, version); got:\n{stderr}"
    );
    assert!(
        stderr.contains("v1"),
        "stderr must enumerate registered versions for the operator; got:\n{stderr}"
    );
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn captain_dispatch_dry_run_exits_0_when_topology_registered() {
    // Negative control for the smoke above: with a registered topology,
    // the preflight must NOT block and `--dry-run` must complete with
    // exit 0 (the existing dry-run shortcut is unchanged).
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let name = "agentry-preflight-smoke-good";
    cleanup_team(&mut conn, name, &[1]).await;
    seed_team(&mut conn, name, 1).await;

    let brief_path =
        std::env::temp_dir().join(format!("captain_dispatch_good_{}.json", std::process::id()));
    std::fs::write(&brief_path, brief_json(name, 1)).expect("write brief tmpfile");

    let out = Command::new(captain_bin())
        .args(["dispatch", "--dry-run"])
        .arg(&brief_path)
        .env("AGENTRY_REDIS__URL", &url)
        .output()
        .expect("spawn captain dispatch");

    let _ = std::fs::remove_file(&brief_path);
    cleanup_team(&mut conn, name, &[1]).await;

    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(
        out.status.code(),
        Some(0),
        "captain dispatch --dry-run on a registered topology must exit 0; got {:?}\nstderr:\n{stderr}",
        out.status.code(),
    );
    assert!(
        !stderr.contains("REFUSING"),
        "stderr must NOT contain REFUSING when topology is registered; got:\n{stderr}"
    );
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn preflight_sorts_versions_numerically_not_lexicographically() {
    // Regression guard: lexicographic sort would order
    // `["v1", "v10", "v2"]`. Once a topology reaches v10, the operator
    // diagnostic would misorder. Numeric sort keeps `v10` after `v9`.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let name = "agentry-preflight-test-E";
    cleanup_team(&mut conn, name, &[1, 2, 10, 99]).await;
    seed_team(&mut conn, name, 1).await;
    seed_team(&mut conn, name, 10).await;
    seed_team(&mut conn, name, 2).await;

    let result = verify_topology_registered(&mut conn, &VersionedRef::new(name, 99)).await;

    cleanup_team(&mut conn, name, &[1, 2, 10, 99]).await;
    match result {
        DispatchPreflight::MissingTopology {
            version: 99,
            available,
            ..
        } => {
            assert_eq!(
                available,
                vec!["v1".to_string(), "v2".to_string(), "v10".to_string()],
                "preflight must sort numerically — v10 follows v2, not v1"
            );
        }
        other => panic!("expected MissingTopology; got {other:?}"),
    }
}
