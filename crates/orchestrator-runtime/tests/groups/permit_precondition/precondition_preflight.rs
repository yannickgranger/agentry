//! Regression tests for
//! [`orchestrator_runtime::dispatch_preflight::verify_brief_preconditions`]
//! (issue #1192 — `captain dispatch` silent-elide on missing
//! topology-required payload fields).
//!
//! Live-Redis like the rest of this crate's redis-integration suite;
//! gate on `AGENTRY_TEST_REDIS_URL` and stay `#[ignore]` so the
//! workspace-wide `cargo test` pass stays green without a Redis
//! dependency.
//!
//! Run with:
//! `AGENTRY_TEST_REDIS_URL=redis://127.0.0.1:6380 cargo test \
//!     --package orchestrator-runtime --test precondition_preflight_test \
//!     -- --ignored`

use orchestrator_runtime::dispatch_preflight::{verify_brief_preconditions, PreconditionPreflight};
use orchestrator_types::role::{
    AgentRole, PackageManager, PermitScope, RoleName, RoleRef, SubstrateClass, ToolAllowlist,
};
use orchestrator_types::{Brief, RolePrecondition, TeamName, TeamTopology, VersionedRef};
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

/// Build an [`AgentRole`] with the given name + optional precondition.
/// Other fields are filled with minimal placeholder values — the
/// preflight only reads `precondition`, so the rest are inert. Mirrors
/// `tests/precondition_partition_test.rs::role_with_precondition`.
fn role_with_precondition(name: &str, precondition: Option<RolePrecondition>) -> AgentRole {
    AgentRole {
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName(name.to_string()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "docker.io/library/debian:trixie-slim".to_string().into(),
        substrate_class: SubstrateClass::default(),
        package_manager: PackageManager::Apt,
        entrypoint_script: "#!/bin/sh\nexit 0\n".to_string(),
        exitpoint_script: None,
        binaries: vec![],
        mcp_servers: vec![],
        tool_allowlist: ToolAllowlist(vec![]),
        allowed_tools: None,
        permit_scope: PermitScope(vec![]),
        passthru_env: vec![],
        mounts: vec![],
        workspace_mount: None,
        sccache: false,
        precondition,
        extra_bootstrap: vec![],
        tool_packs: vec![],
        recon_phase: false,
        container_redis_url: None,
    }
}

async fn seed_role(conn: &mut ConnectionManager, role: &AgentRole) {
    let key = format!("agentry:role:{}:v{}", role.name.0, role.version);
    let body = serde_json::to_string(role).expect("serialize role");
    let _: () = conn.set(&key, body).await.expect("seed role SET");
}

async fn cleanup_roles(conn: &mut ConnectionManager, names: &[&str]) {
    for name in names {
        let key = format!("agentry:role:{name}:v1");
        let _: redis::RedisResult<()> = conn.del(&key).await;
    }
}

fn team_with_roles(name: &str, roles: &[&str]) -> TeamTopology {
    let role_refs: Vec<RoleRef> = roles
        .iter()
        .map(|n| RoleRef {
            name: RoleName(n.to_string()),
            version: 1,
        })
        .collect();
    let terminal = role_refs.last().cloned().unwrap_or_else(|| RoleRef {
        name: RoleName("noop".into()),
        version: 1,
    });
    TeamTopology {
        name: TeamName(name.to_string()),
        version: 1,
        terminal_role: terminal,
        roles: role_refs,
        message_graph: Vec::new(),
        max_retries: 0,
        node_classes: Default::default(),
    }
}

fn brief_with_payload(payload: serde_json::Value) -> Brief {
    Brief::new(
        "precondition-test",
        VersionedRef {
            name: "agentry-precondition-test".to_string(),
            version: 1,
        },
        payload,
    )
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn precondition_preflight_ok_when_payload_has_field() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let role_name = "preflight-role-A";
    cleanup_roles(&mut conn, &[role_name]).await;
    let role = role_with_precondition(
        role_name,
        Some(RolePrecondition::RequiresBundlePath {
            ptr: "/acceptance_criteria".into(),
        }),
    );
    seed_role(&mut conn, &role).await;
    let team = team_with_roles("agentry-precondition-test", &[role_name]);
    let brief = brief_with_payload(serde_json::json!({
        "acceptance_criteria": ["one bullet", "two bullets"],
    }));

    let outcome = verify_brief_preconditions(&mut conn, &team, &brief).await;

    cleanup_roles(&mut conn, &[role_name]).await;
    assert_eq!(outcome, PreconditionPreflight::Ok);
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn precondition_preflight_refuses_when_payload_missing_field() {
    // This is the #1192 regression: a brief that omits
    // `acceptance_criteria` against a topology whose ac-verifier roles
    // each declare `requires_bundle_path: /acceptance_criteria` MUST
    // surface a structured refusal — NOT silently dispatch a brief the
    // daemon will elide-ship.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let role_name = "preflight-role-B";
    cleanup_roles(&mut conn, &[role_name]).await;
    let role = role_with_precondition(
        role_name,
        Some(RolePrecondition::RequiresBundlePath {
            ptr: "/acceptance_criteria".into(),
        }),
    );
    seed_role(&mut conn, &role).await;
    let team = team_with_roles("agentry-precondition-test", &[role_name]);
    let brief = brief_with_payload(serde_json::json!({}));

    let outcome = verify_brief_preconditions(&mut conn, &team, &brief).await;

    cleanup_roles(&mut conn, &[role_name]).await;
    match outcome {
        PreconditionPreflight::UnsatisfiedPreconditions(unsatisfied) => {
            assert_eq!(unsatisfied.len(), 1);
            assert_eq!(unsatisfied[0].role, role_name);
            assert_eq!(unsatisfied[0].pointer, "/acceptance_criteria");
        }
        other => panic!("expected UnsatisfiedPreconditions; got {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn precondition_preflight_refuses_when_required_array_is_empty() {
    // Closes the silent-equivalent surface: `acceptance_criteria: []`
    // is the same dispatch failure as `acceptance_criteria: null` or
    // an absent field — the precondition predicate treats all three as
    // unsatisfied. Issue #1192 explicitly calls out this case as a
    // separate acceptance criterion.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let role_name = "preflight-role-C";
    cleanup_roles(&mut conn, &[role_name]).await;
    let role = role_with_precondition(
        role_name,
        Some(RolePrecondition::RequiresBundlePath {
            ptr: "/acceptance_criteria".into(),
        }),
    );
    seed_role(&mut conn, &role).await;
    let team = team_with_roles("agentry-precondition-test", &[role_name]);
    let brief = brief_with_payload(serde_json::json!({
        "acceptance_criteria": [],
    }));

    let outcome = verify_brief_preconditions(&mut conn, &team, &brief).await;

    cleanup_roles(&mut conn, &[role_name]).await;
    match outcome {
        PreconditionPreflight::UnsatisfiedPreconditions(unsatisfied) => {
            assert_eq!(unsatisfied.len(), 1);
            assert_eq!(unsatisfied[0].pointer, "/acceptance_criteria");
        }
        other => panic!("expected UnsatisfiedPreconditions on empty array; got {other:?}"),
    }
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn precondition_preflight_ok_when_no_role_declares_precondition() {
    // A topology where no role declares a precondition (e.g. every role
    // is unconditionally spawned) must NOT refuse the brief — the
    // preflight is additive, not a synthetic precondition.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let role_name = "preflight-role-D";
    cleanup_roles(&mut conn, &[role_name]).await;
    let role = role_with_precondition(role_name, None);
    seed_role(&mut conn, &role).await;
    let team = team_with_roles("agentry-precondition-test", &[role_name]);
    let brief = brief_with_payload(serde_json::json!({}));

    let outcome = verify_brief_preconditions(&mut conn, &team, &brief).await;

    cleanup_roles(&mut conn, &[role_name]).await;
    assert_eq!(outcome, PreconditionPreflight::Ok);
}

async fn seed_team(conn: &mut ConnectionManager, team: &TeamTopology) {
    let key = format!("agentry:team:{}:v{}", team.name.0, team.version);
    let body = serde_json::to_string(team).expect("serialize team");
    let _: () = conn.set(&key, body).await.expect("seed team SET");
}

async fn cleanup_team(conn: &mut ConnectionManager, name: &str, version: u32) {
    let key = format!("agentry:team:{name}:v{version}");
    let _: redis::RedisResult<()> = conn.del(&key).await;
}

fn brief_dispatch_json(topology_name: &str, payload: serde_json::Value) -> String {
    serde_json::json!({
        "id": format!("brf_precondition_smoke_{topology_name}"),
        "project": null,
        "topology": { "name": topology_name, "version": 1 },
        "payload": payload,
        "budget": { "max_wall_seconds": 900 },
        "escalation": "autonomous",
        "parent_brief": null,
        "submitted_by": "precondition-smoke-test",
        "submitted_at": "2026-05-26T10:00:00Z"
    })
    .to_string()
}

fn captain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_captain")
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn captain_dispatch_dry_run_exits_1_when_precondition_unsatisfied() {
    // Binary-level wiring guard for #1192. The helper-level tests above
    // exercise `verify_brief_preconditions` directly; without this test,
    // removing the precondition probe from `run_dispatch_preflight`'s
    // call chain in `captain.rs` would leave the helper-level tests
    // green while disconnecting the actual dispatch path. This test
    // exercises the full `captain dispatch --dry-run` exit-code +
    // stderr surface for the precondition refusal.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let role_name = "preflight-smoke-precondition";
    let team_name = "agentry-precondition-smoke";
    let payload_pointer = "/acceptance_criteria";
    cleanup_roles(&mut conn, &[role_name]).await;
    cleanup_team(&mut conn, team_name, 1).await;
    let role = role_with_precondition(
        role_name,
        Some(RolePrecondition::RequiresBundlePath {
            ptr: payload_pointer.into(),
        }),
    );
    seed_role(&mut conn, &role).await;
    let team = team_with_roles(team_name, &[role_name]);
    seed_team(&mut conn, &team).await;

    // Brief that omits acceptance_criteria — payload has only
    // target_repo so the captain CLI's target_repo gate passes and we
    // reach the precondition probe.
    let brief_path = std::env::temp_dir().join(format!(
        "captain_dispatch_precondition_{}.json",
        std::process::id()
    ));
    let brief_text = brief_dispatch_json(
        team_name,
        serde_json::json!({
            "target_repo": "yg/agentry",
            "issue_title": "smoke",
            "issue_body": "smoke",
            "acceptance": "true",
            "base_branch": "develop",
            "pr_title": "smoke",
            "pr_body": "smoke",
        }),
    );
    std::fs::write(&brief_path, brief_text).expect("write brief tmpfile");

    let out = Command::new(captain_bin())
        .args(["dispatch", "--dry-run"])
        .arg(&brief_path)
        .env("AGENTRY_REDIS__URL", &url)
        .output()
        .expect("spawn captain dispatch");

    let _ = std::fs::remove_file(&brief_path);
    cleanup_roles(&mut conn, &[role_name]).await;
    cleanup_team(&mut conn, team_name, 1).await;

    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(
        out.status.code(),
        Some(1),
        "captain dispatch --dry-run on a brief missing a topology-required \
         payload field must exit 1; got {:?}\nstderr:\n{stderr}",
        out.status.code(),
    );
    assert!(
        stderr.contains("REFUSING"),
        "stderr must contain the REFUSING diagnostic for #1192; got:\n{stderr}"
    );
    assert!(
        stderr.contains(role_name),
        "stderr must name the role that declared the unsatisfied precondition; got:\n{stderr}"
    );
    assert!(
        stderr.contains(payload_pointer),
        "stderr must name the JSON pointer for the missing field; got:\n{stderr}"
    );
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn precondition_preflight_lists_every_unsatisfied_role_in_team() {
    // A topology with multiple roles each requiring a different payload
    // field must surface the FULL set on a single dispatch — not just
    // the first one found, since the operator wants to fix all the
    // unmet preconditions before re-dispatching.
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let names = [
        "preflight-role-E1",
        "preflight-role-E2",
        "preflight-role-E3",
    ];
    cleanup_roles(&mut conn, &names).await;
    let r1 = role_with_precondition(
        names[0],
        Some(RolePrecondition::RequiresBundlePath {
            ptr: "/acceptance_criteria".into(),
        }),
    );
    let r2 = role_with_precondition(
        names[1],
        Some(RolePrecondition::RequiresBundlePath {
            ptr: "/spec_path".into(),
        }),
    );
    let r3 = role_with_precondition(names[2], None); // no precondition; should NOT appear
    seed_role(&mut conn, &r1).await;
    seed_role(&mut conn, &r2).await;
    seed_role(&mut conn, &r3).await;
    let team = team_with_roles("agentry-precondition-test", &names);
    let brief = brief_with_payload(serde_json::json!({}));

    let outcome = verify_brief_preconditions(&mut conn, &team, &brief).await;

    cleanup_roles(&mut conn, &names).await;
    match outcome {
        PreconditionPreflight::UnsatisfiedPreconditions(unsatisfied) => {
            assert_eq!(unsatisfied.len(), 2, "got {unsatisfied:?}");
            let mut pointers: Vec<String> = unsatisfied.iter().map(|u| u.pointer.clone()).collect();
            pointers.sort();
            assert_eq!(pointers, vec!["/acceptance_criteria", "/spec_path"]);
        }
        other => panic!("expected UnsatisfiedPreconditions naming 2 roles; got {other:?}"),
    }
}
