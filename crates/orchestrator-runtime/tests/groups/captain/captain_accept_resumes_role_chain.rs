//! Steady-state regression fence for `captain decide accept`.
//!
//! Pre-fix, when a coder reported `cause: self_review_disagreed` the
//! daemon's `handle_brief` returned `VerdictKind::Failed` at the
//! `self_review_disagreed` branch (daemon.rs:1180-1193). The
//! per-brief task EXITED. After captain decide flipped the FSM from
//! `Walking{OperatorDecision}` to `Walking{run_data: None, ..}`, no
//! outer-loop iteration re-fired, so the downstream role(s) never
//! spawned. The only re-entry path was
//! `daemon_resume::reattach_brief` on the next daemon boot — which is
//! why operators encoded `fresh_daemon` in the brief names they used to
//! recover (e.g. `brf_captain_tests_glean_v02_s1_v4_fresh_daemon`).
//!
//! The fix replaced the early return with a polling loop that observes
//! `read_brief_state` and `continue 'outer` once the FSM advances out
//! of the park. This test pins the post-fix invariant: after the test
//! calls `cli_decide::run_accept`, the next outer-iteration spawns
//! `ac-verifier-claude-agentry` WITHOUT a daemon restart, observed via
//! a `TestSpawner` recorder.
//!
//! Gated `#[ignore]` against `AGENTRY_TEST_REDIS_URL` like the rest of
//! this crate's live-Redis suite — the FSM driver, the captain CLI, and
//! the team-orchestration polling loop are all real Redis-backed
//! components in this test; only the container substrate is mocked.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test captain_accept_resumes_role_chain_test -- --ignored`

use crate::scripted_executor::{Script, ScriptedAction, ScriptedExecutor};
use ed25519_dalek::SigningKey;
use orchestrator_infra::config::RedisConfig;
use orchestrator_infra::redis_io as infra_redis_io;
use orchestrator_infra::Config;
use orchestrator_runtime::cli_decide;
use orchestrator_runtime::daemon::handle_brief;
use orchestrator_runtime::lifecycle_driver::{
    build_walk_config, derive_entry_node, projector_task,
};
use orchestrator_runtime::lifecycle_redis::{RedisEventSource, RedisStateProjector};
use orchestrator_runtime::orchestration_ports::ForgePort;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, DisagreementSummary};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::{MessageEdge, TeamName, TeamTopology};
use orchestrator_types::{
    AgentRole, Brief, BriefId, Budget, DoneReason, EventVerdict, PackageManager, PermitScope,
    RoleName, RoleRef, SubstrateClass, ToolAllowlist, VersionedRef,
};
use rand_core::OsRng;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

const TEAM_NAME: &str = "agentry-self-host-v0";
const TEAM_VERSION: u32 = 1;
const CODER_ROLE: &str = "coder-claude-agentry";
const ACV_ROLE: &str = "ac-verifier-claude-agentry";

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

struct NoopForgePort;

#[async_trait::async_trait]
impl ForgePort for NoopForgePort {
    async fn fetch_brief_profile(
        &self,
        _brief: &Brief,
        _cfg: &Config,
    ) -> Option<orchestrator_types::Profile> {
        None
    }
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

fn cfg_with_url(url: &str) -> Config {
    Config {
        redis: RedisConfig::for_url(url),
        ..Config::default()
    }
}

fn stub_role(name: &str) -> AgentRole {
    // workspace_mount intentionally None: the test exercises the
    // post-captain-decide spawn path, which has no dependency on
    // workspace allocation. Skipping the mount keeps handle_brief out
    // of the `workspace::allocate` branch (which would clone a target
    // repo) without changing the polling-loop behaviour under test.
    AgentRole {
        sidecars: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName(name.to_string()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "alpine:3.21".into(),
        substrate_class: SubstrateClass::default(),
        package_manager: PackageManager::Apk,
        entrypoint_script: "#!/bin/sh\nexit 0\n".into(),
        exitpoint_script: None,
        binaries: Vec::new(),
        mcp_servers: Vec::new(),
        tool_allowlist: ToolAllowlist::default(),
        allowed_tools: None,
        permit_scope: PermitScope::default(),
        passthru_env: Vec::new(),
        mounts: Vec::new(),
        workspace_mount: None,
        sccache: false,
        extra_bootstrap: Vec::new(),
        precondition: None,
        tool_packs: Vec::new(),
        recon_phase: false,
        container_redis_url: None,
    }
}

fn build_test_topology() -> TeamTopology {
    let coder = RoleRef {
        name: RoleName(CODER_ROLE.into()),
        version: 1,
    };
    let acv = RoleRef {
        name: RoleName(ACV_ROLE.into()),
        version: 1,
    };
    TeamTopology {
        name: TeamName(TEAM_NAME.into()),
        version: TEAM_VERSION,
        roles: vec![coder.clone(), acv.clone()],
        message_graph: vec![MessageEdge {
            from: coder,
            to: acv.clone(),
            permit_overrides_from: None,
            rework_target: None,
            gate_policy: None,
        }],
        terminal_role: acv,
        max_retries: 2,
        node_classes: HashMap::new(),
    }
}

async fn cleanup(conn: &mut ConnectionManager, brief_id: &str) {
    let keys = [
        format!("agentry:brief:{brief_id}:state"),
        format!("agentry:brief:{brief_id}:state_log"),
        format!("agentry:brief:{brief_id}:trace"),
        format!("agentry:brief:{brief_id}:state_projector_cursor"),
        format!("agentry:brief:{brief_id}:body"),
        format!("agentry:team:{TEAM_NAME}:v{TEAM_VERSION}"),
        format!("agentry:role:{CODER_ROLE}:v1"),
        format!("agentry:role:{ACV_ROLE}:v1"),
    ];
    for k in keys {
        let _: redis::RedisResult<i64> = conn.del(k).await;
    }
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn captain_accept_resumes_role_chain_without_daemon_restart() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let cfg = cfg_with_url(&url);

    let brief_id_str = format!(
        "brf_captain_accept_resumes_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );

    // Pre-clean to make the test idempotent if a prior failed run left
    // any keys behind (cleanup runs in the happy path; abort/panic may
    // skip it).
    cleanup(&mut conn, &brief_id_str).await;

    let coder = stub_role(CODER_ROLE);
    let acv = stub_role(ACV_ROLE);
    infra_redis_io::save_role(&mut conn, &coder)
        .await
        .expect("save coder role");
    infra_redis_io::save_role(&mut conn, &acv)
        .await
        .expect("save acv role");
    let topology = build_test_topology();
    infra_redis_io::save_team(&mut conn, &topology)
        .await
        .expect("save team");

    let payload = serde_json::json!({
        "target_repo": "yg/agentry",
        "base_branch": "develop",
        "forge_host": "agency.lab:3000",
    });
    let mut brief = Brief::new(
        "test-captain-accept",
        VersionedRef::new(TEAM_NAME, TEAM_VERSION),
        payload,
    );
    brief.id = BriefId(brief_id_str.clone());
    brief.budget = Budget {
        max_wall_seconds: Some(3600),
        ..Budget::default()
    };

    let signing_key = SigningKey::generate(&mut OsRng);

    // Reproduce the former TestSpawner scenario via the shared
    // `ScriptedExecutor`: the coder's FIRST dispatch emits
    // `Done(Failed, self_review_disagreed)` so the FSM translates it into
    // `BriefEvent::CoderDisagreed` and parks at `Walking{OperatorDecision}`;
    // every later dispatch (the post-captain-decide ac-verifier) has no
    // scripted action queued and so parks forever (`ScriptedAction::Block`).
    let mut script = HashMap::new();
    script.insert(
        CODER_ROLE.to_string(),
        VecDeque::from([ScriptedAction::EmitDone {
            verdict: EventVerdict::Failed,
            reason: Some(DoneReason {
                cause: "self_review_disagreed".into(),
                exit_code: None,
                disagreements: vec![DisagreementSummary {
                    verb: "UPDATE x: do y".into(),
                    applied_form: "did z instead".into(),
                    rationale: "z is better".into(),
                    spec_ref: None,
                    lane: Default::default(),
                }],
            }),
        }]),
    );
    let spawner = Arc::new(ScriptedExecutor::new(conn.clone(), Script::new(script)));
    let spawn_log = spawner.spawn_log();
    let dispatch_notify = spawner.dispatch_notify();

    // FSM driver runs in parallel with `handle_brief` so the
    // CoderDisagreed → Walking{OperatorDecision} and
    // CaptainAccepted → Walking{run_data: None, ..} transitions
    // actually fire. Production wires this same pair from `daemon::run`.
    let walk_config = build_walk_config(&topology);
    let entry = derive_entry_node(&walk_config).expect("entry node");
    let event_conn = open_conn(&url).await;
    let source = Box::new(RedisEventSource::new(
        event_conn,
        brief.id.clone(),
        entry.0.clone(),
    ));
    let projector = Box::new(RedisStateProjector::new(conn.clone(), brief.id.clone()));
    let fsm_task = tokio::spawn(projector_task(
        brief.id.clone(),
        source,
        projector,
        Some(conn.clone()),
        Arc::new(walk_config),
        Arc::new(entry),
        None,
        None,
        None,
    ));

    let handle_brief_brief = brief.clone();
    let handle_brief_cfg = cfg.clone();
    let handle_brief_spawner = Arc::clone(&spawner);
    let mut handle_brief_conn = conn.clone();
    let handle_task = tokio::spawn(async move {
        handle_brief(
            &mut handle_brief_conn,
            handle_brief_spawner.as_ref(),
            &handle_brief_brief,
            &handle_brief_cfg,
            &signing_key,
            &NoopForgePort,
        )
        .await
    });

    // Step 1 — wait for the FSM to park at Walking{OperatorDecision}.
    let parked = tokio::time::timeout(Duration::from_secs(10), async {
        let mut xread_conn = conn.clone();
        let stream_key = format!("agentry:brief:{}:state_log", brief.id.0);
        let mut last_id = "0".to_string();
        loop {
            let reply: redis::RedisResult<redis::Value> = redis::cmd("XREAD")
                .arg("COUNT")
                .arg(1)
                .arg("BLOCK")
                .arg(500u64)
                .arg("STREAMS")
                .arg(&stream_key)
                .arg(last_id.as_str())
                .query_async(&mut xread_conn)
                .await;
            let Ok(redis::Value::Array(streams)) = reply else {
                continue;
            };
            let Some(redis::Value::Array(stream_entry)) = streams.into_iter().next() else {
                continue;
            };
            let Some(redis::Value::Array(entries)) = stream_entry.into_iter().nth(1) else {
                continue;
            };
            let Some(redis::Value::Array(entry)) = entries.into_iter().next() else {
                continue;
            };
            let mut entry_iter = entry.into_iter();
            let entry_id = match entry_iter.next() {
                Some(redis::Value::BulkString(b)) => String::from_utf8(b).unwrap_or_default(),
                _ => continue,
            };
            let fields = match entry_iter.next() {
                Some(redis::Value::Array(f)) => f,
                _ => {
                    last_id = entry_id;
                    continue;
                }
            };
            let mut i = 0;
            while i + 1 < fields.len() {
                if let (redis::Value::BulkString(name), redis::Value::BulkString(value)) =
                    (&fields[i], &fields[i + 1])
                {
                    if name == b"record" {
                        if let Ok(json) = std::str::from_utf8(value) {
                            if let Ok(rec) = serde_json::from_str::<BriefStateRecord>(json) {
                                if matches!(
                                    rec.state,
                                    BriefState::Walking {
                                        run_data: RunData::OperatorDecision { .. },
                                        ..
                                    }
                                ) {
                                    return;
                                }
                            }
                        }
                    }
                }
                i += 2;
            }
            last_id = entry_id;
        }
    })
    .await;

    if parked.is_err() {
        handle_task.abort();
        fsm_task.abort();
        cleanup(&mut conn, &brief.id.0).await;
        panic!("FSM must reach Walking{{OperatorDecision}} within 10s");
    }

    // Step 2 — push CaptainAccepted via the captain decide CLI.
    let accept_result = cli_decide::run_accept(&cfg, &brief.id.0).await;
    if let Err(e) = accept_result {
        handle_task.abort();
        fsm_task.abort();
        cleanup(&mut conn, &brief.id.0).await;
        panic!("run_accept must succeed for parked brief: {e:?}");
    }

    // Step 3 — wait for the downstream `ac-verifier-claude-agentry`
    // spawn. Pre-fix: never occurs (handle_brief returned early). With
    // verb 1 applied: the polling loop observes
    // `Walking{run_data: None, ..}` after the FSM driver applies
    // CaptainAccepted, executes `continue 'outer`, and the next
    // iteration's read_walking_view picks up the advanced ready set and
    // dispatches ac-verifier.
    let result = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            {
                let log = spawn_log.lock().expect("spawn log mutex").clone();
                if log.iter().any(|name| name == ACV_ROLE) {
                    return log;
                }
            }
            dispatch_notify.notified().await;
        }
    })
    .await;

    handle_task.abort();
    fsm_task.abort();
    cleanup(&mut conn, &brief.id.0).await;

    let spawn_log_final = result.expect(
        "post-CaptainAccepted spawn of ac-verifier-claude-agentry must occur within 30s — \
         pre-fix `handle_brief` returned early at the self_review_disagreed branch and only \
         `daemon_resume::reattach_brief` on a fresh daemon boot could re-fire the outer loop",
    );
    assert!(
        spawn_log_final.iter().any(|name| name == CODER_ROLE),
        "TestSpawner must have observed the initial coder spawn, got {spawn_log_final:?}",
    );
    assert!(
        spawn_log_final.iter().any(|name| name == ACV_ROLE),
        "TestSpawner must have observed the post-CaptainAccepted ac-verifier spawn, got {spawn_log_final:?}",
    );
}
