//! Behavior test for the coder two-pass recon lifecycle (EPIC #1499
//! slice #1500).
//!
//! `LocalPodmanExecutor::dispatch` plans its container passes from the
//! resolved role's `recon_phase` flag: `true` runs a `:ro` FSM-suppressed
//! recon pass followed by the canonical `:rw` write pass; `false`/absent
//! runs the single `:rw` write pass unchanged. This test injects a
//! recording `Spawner` via `LocalPodmanExecutor::with_spawner` and asserts
//! the per-pass `(workspace_mount.readonly, recon_pass)` tuples —
//! the substrate wiring that the production `PodmanSpawner` then honours by
//! mounting `:ro`/`:rw` and eliding/emitting FSM trace events.
//!
//! Env-injected Redis — no hardcoded connection string. The role must be
//! resolvable via `fetch_role`, so the test seeds it into Redis. When
//! `AGENTRY_REDIS__URL` is absent the test returns early (passes trivially)
//! so the workspace-wide `cargo test` pass stays green without a Redis
//! dependency; the verifier substrate always provides Redis so the
//! recording assertions actually run there. NOT `#[ignore]`d, so an
//! `--ignored`-free run still exercises the body when Redis is reachable.

use async_trait::async_trait;
use ed25519_dalek::SigningKey;
use execution_podman::spawner::{AgentHandle, AgentOutcome, RunAgentCtx, Spawner};
use execution_podman::LocalPodmanExecutor;
use orchestrator_infra::redis_io as infra_redis_io;
use orchestrator_runtime::executor::Executor;
use orchestrator_types::{
    now, AgentRole, Brief, BriefId, Locality, PackageManager, PermitScope, ResourceClass, RoleName,
    RoleRef, RoleSpec, TeamContext, ToolAllowlist, Verdict, VerdictKind, VersionedRef, WorkPermit,
    WorkspaceMount,
};
use rand_core::OsRng;
use redis::aio::ConnectionManager;
use std::sync::{Arc, Mutex};

/// Production trace-writer factory for the executor constructor. The recording
/// spawner never drives the trace path, so this is constructed but not invoked
/// here; it matches the production wiring (`RedisTraceWriter` behind the kernel
/// `TraceWriter` port).
fn prod_trace_writer_factory() -> execution_podman::spawner::TraceWriterFactory {
    Arc::new(|conn| {
        Box::new(orchestrator_runtime::lifecycle_redis::RedisTraceWriter::new(conn))
            as Box<dyn orchestrator_types::TraceWriter + Send>
    })
}

/// Env-injected Redis URL — no hardcoded connection string. Tests that
/// can't reach Redis pass trivially so CI without a redis container stays
/// green.
fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("redis client");
    ConnectionManager::new(client).await.expect("redis conn")
}

/// One observed `run_agent` call: the workspace mount's read-only flag (or
/// `None` when the role declares no workspace mount) plus the
/// `recon_pass` flag the pass carried.
type PassRecord = (Option<bool>, bool);

/// Recording `Spawner` double. Pushes each pass's
/// `(workspace_mount.readonly, recon_pass)` into a shared vec and
/// returns a canned `Shipped` outcome — the dispatch path discards every
/// outcome except the last, so the verdict value is not load-bearing here.
///
/// `emit_recon_decision` controls whether the suppressed recon pass writes a
/// valid `decision.json` to the brief's scratch dir: `true` exercises the
/// write-pass gate's unlock path (slice 1502); `false` leaves the scratch dir
/// empty so the gate blocks and the write pass is skipped.
struct RecordingSpawner {
    calls: Arc<Mutex<Vec<PassRecord>>>,
    emit_recon_decision: bool,
}

impl RecordingSpawner {
    fn new() -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            emit_recon_decision: true,
        }
    }

    /// A recorder whose recon pass does NOT emit a decision artifact — the
    /// gate blocks and the write pass never runs.
    fn without_recon_decision() -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            emit_recon_decision: false,
        }
    }

    fn calls(&self) -> Arc<Mutex<Vec<PassRecord>>> {
        Arc::clone(&self.calls)
    }
}

#[async_trait]
impl Spawner for RecordingSpawner {
    async fn run_agent(
        &self,
        ctx: RunAgentCtx<'_>,
        _conn: &mut ConnectionManager,
    ) -> orchestrator_infra::Result<AgentOutcome> {
        let readonly = ctx.role.workspace_mount.as_ref().map(|m| m.readonly);
        self.calls
            .lock()
            .expect("calls mutex")
            .push((readonly, ctx.recon_pass));
        // Emulate the (not-yet-activated) recon pass: on the suppressed
        // recon pass, write a minimal valid ReconDecision to the per-brief
        // scratch dir so the write-pass gate (slice 1502) unlocks. The real
        // recon pass writes this artifact once recon emission is activated
        // (later slice); the double stands in for it so the two-pass
        // dispatch path is exercised end-to-end through the gate.
        if ctx.recon_pass && self.emit_recon_decision {
            if let Some(ws) = ctx.workspace {
                std::fs::create_dir_all(&ws.scratch_path).expect("create scratch dir");
                std::fs::write(
                    ws.scratch_path.join("decision.json"),
                    r#"{"citations":[{"claim":"AgentOutcome.handle is moved out, not borrowed","file":"crates/execution-podman/src/spawner.rs","line_start":58,"line_end":63}]}"#,
                )
                .expect("write recon decision");
            }
        }
        let agent_id = ctx.permit.agent_id.clone();
        Ok(AgentOutcome {
            handle: AgentHandle {
                agent_id: agent_id.clone(),
                container_name: format!("recording-{agent_id}"),
            },
            verdict: Verdict::new(ctx.brief.id.clone(), VerdictKind::Shipped),
            outbox: Vec::new(),
        })
    }
}

/// Coder-style role with a workspace mount (so the recorder sees the
/// per-pass `:ro`/`:rw` flag) and the supplied `recon_phase`.
fn coder_role(name: &str, recon_phase: bool) -> AgentRole {
    AgentRole {
        members: vec![],
        profile_class: orchestrator_types::ProfileClass::Other,
        verified_anchor_kinds: vec![],
        name: RoleName(name.into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: "alpine:3.21".into(),
        package_manager: PackageManager::Apk,
        entrypoint_script: "#!/bin/sh\nexit 0\n".into(),
        exitpoint_script: None,
        binaries: vec![],
        mcp_servers: vec![],
        tool_allowlist: ToolAllowlist::default(),
        allowed_tools: None,
        permit_scope: PermitScope::default(),
        passthru_env: vec![],
        mounts: vec![],
        workspace_mount: Some(WorkspaceMount {
            container_path: "/workspace".into(),
            readonly: false,
        }),
        sccache: false,
        prebaked: false,
        extra_bootstrap: vec![],
        precondition: None,
        tool_packs: vec![],
        recon_phase,
        container_redis_url: None,
    }
}

fn permit_for(brief_id: &BriefId, role: &AgentRole) -> WorkPermit {
    WorkPermit {
        permit_id: format!("prm_{}", uuid::Uuid::now_v7()),
        agent_id: format!("agt_{}", uuid::Uuid::now_v7()),
        role: role.name.clone(),
        brief: brief_id.clone(),
        tool_allowlist: role.tool_allowlist.clone(),
        allowed_tools: role.allowed_tools.clone(),
        permit_scope: role.permit_scope.clone(),
        max_tokens: None,
        max_wall_seconds: Some(900),
        max_usd: None,
        expires_at: now() + chrono::Duration::hours(2),
        issued_at: now(),
        signature: None,
    }
}

fn role_spec_for(brief: Brief, role: &AgentRole) -> RoleSpec {
    let permit = permit_for(&brief.id, role);
    RoleSpec {
        brief,
        role_kind: RoleRef {
            name: role.name.clone(),
            version: role.version,
        },
        permit,
        resource_class: ResourceClass::Bulk,
        locality: Locality::Bulk,
        team_context: TeamContext::default(),
        profile: None,
        workspace_source: None,
        default_forge_host: Some("agency.lab:3000".into()),
        forge_tls_insecure: true,
        default_cluster_window_seconds: 604_800,
    }
}

fn fresh_brief_id(tag: &str) -> BriefId {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    BriefId(format!("test_recon_{tag}_{}_{}", std::process::id(), nanos))
}

fn unique_role_name(tag: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    format!("zz-recon-{tag}-{}-{}", std::process::id(), nanos)
}

async fn cleanup(conn: &mut ConnectionManager, brief_id: &str, role_name: &str) {
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(format!("agentry:brief:{brief_id}:trace"))
        .arg(format!("agentry:role:{role_name}:v1"))
        .query_async(conn)
        .await;
}

#[tokio::test]
async fn recon_phase_plans_two_passes() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping recon two-pass dispatch test");
        return;
    };
    let mut conn = open_conn(&url).await;

    let role_name = unique_role_name("two-pass");
    let role = coder_role(&role_name, true);
    infra_redis_io::save_role(&mut conn, &role)
        .await
        .expect("seed recon_phase=true role");

    let brief_id = fresh_brief_id("two-pass");
    let mut brief = Brief::new(
        "recon-two-pass-test",
        VersionedRef::new("agentry-self-host-v0", 1),
        serde_json::json!({ "target_repo": "yg/agentry", "base_branch": "develop" }),
    );
    brief.id = brief_id.clone();

    let spawner = RecordingSpawner::new();
    let calls = spawner.calls();
    let signing_key = SigningKey::generate(&mut OsRng);
    let executor = LocalPodmanExecutor::with_spawner(
        conn.clone(),
        signing_key.verifying_key(),
        Arc::new(spawner),
        orchestrator_runtime::workspace::root(),
        prod_trace_writer_factory(),
    );

    let spec = role_spec_for(brief, &role);
    let dispatch_result = executor.dispatch(spec, &role).await;

    let observed = calls.lock().expect("calls mutex").clone();
    cleanup(&mut conn, &brief_id.0, &role_name).await;

    dispatch_result.expect("two-pass dispatch must succeed against the recording spawner");
    assert_eq!(
        observed,
        vec![(Some(true), true), (Some(false), false)],
        "recon_phase=true must run a :ro FSM-suppressed recon pass then the :rw write pass; \
         observed {observed:?}"
    );
}

#[tokio::test]
async fn recon_phase_false_single_pass() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping recon single-pass dispatch test");
        return;
    };
    let mut conn = open_conn(&url).await;

    let role_name = unique_role_name("single-pass");
    let role = coder_role(&role_name, false);
    infra_redis_io::save_role(&mut conn, &role)
        .await
        .expect("seed recon_phase=false role");

    let brief_id = fresh_brief_id("single-pass");
    let mut brief = Brief::new(
        "recon-single-pass-test",
        VersionedRef::new("agentry-self-host-v0", 1),
        serde_json::json!({ "target_repo": "yg/agentry", "base_branch": "develop" }),
    );
    brief.id = brief_id.clone();

    let spawner = RecordingSpawner::new();
    let calls = spawner.calls();
    let signing_key = SigningKey::generate(&mut OsRng);
    let executor = LocalPodmanExecutor::with_spawner(
        conn.clone(),
        signing_key.verifying_key(),
        Arc::new(spawner),
        orchestrator_runtime::workspace::root(),
        prod_trace_writer_factory(),
    );

    let spec = role_spec_for(brief, &role);
    let dispatch_result = executor.dispatch(spec, &role).await;

    let observed = calls.lock().expect("calls mutex").clone();
    cleanup(&mut conn, &brief_id.0, &role_name).await;

    dispatch_result.expect("single-pass dispatch must succeed against the recording spawner");
    assert_eq!(
        observed,
        vec![(Some(false), false)],
        "recon_phase=false must run exactly one :rw write pass with FSM events emitted; \
         observed {observed:?}"
    );
}

#[tokio::test]
async fn recon_gate_blocks_write_pass_when_no_decision() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping recon gate-block dispatch test");
        return;
    };
    let mut conn = open_conn(&url).await;

    let role_name = unique_role_name("gate-block");
    let role = coder_role(&role_name, true);
    infra_redis_io::save_role(&mut conn, &role)
        .await
        .expect("seed recon_phase=true role");

    let brief_id = fresh_brief_id("gate-block");
    let mut brief = Brief::new(
        "recon-gate-block-test",
        VersionedRef::new("agentry-self-host-v0", 1),
        serde_json::json!({ "target_repo": "yg/agentry", "base_branch": "develop" }),
    );
    brief.id = brief_id.clone();

    // The recon pass emits NO decision artifact — the gate must block the
    // write pass and surface a terminal ReworkNeeded.
    let spawner = RecordingSpawner::without_recon_decision();
    let calls = spawner.calls();
    let signing_key = SigningKey::generate(&mut OsRng);
    let executor = LocalPodmanExecutor::with_spawner(
        conn.clone(),
        signing_key.verifying_key(),
        Arc::new(spawner),
        orchestrator_runtime::workspace::root(),
        prod_trace_writer_factory(),
    );

    let spec = role_spec_for(brief, &role);
    let handle = executor
        .dispatch(spec, &role)
        .await
        .expect("dispatch must succeed (it surfaces the block as an outcome, not an Err)");
    let outcome = executor
        .await_outcome(&handle)
        .await
        .expect("a blocked write pass must still register a terminal outcome");

    // Projector-translatability regression guard (slice 1502 review): the block
    // must emit a `spawned` Event carrying `role_name` (so `translate_spawn`
    // decodes CoderStarted) and an `EventKind::Done` (so `translate_done`
    // decodes RoleDone) — NOT dead-write trace entries the projector drops.
    let trace_events: Vec<orchestrator_types::Event> = orchestrator_infra::redis_io::xrange(
        &mut conn,
        &format!("agentry:brief:{}:trace", brief_id.0),
        "-",
        "+",
    )
    .await
    .unwrap_or_default()
    .into_iter()
    .filter_map(|entry| {
        entry
            .fields
            .get("event")
            .and_then(orchestrator_infra::redis_io::redis_value_as_str)
            .and_then(|s| serde_json::from_str::<orchestrator_types::Event>(&s).ok())
    })
    .collect();
    assert!(
        trace_events.iter().any(|e| matches!(
            &e.kind,
            orchestrator_types::EventKind::Event { payload }
                if payload.get("agent_event").and_then(serde_json::Value::as_str) == Some("spawned")
                    && payload.get("role_name").is_some()
        )),
        "block must emit a translatable CoderStarted (spawned Event with role_name)"
    );
    assert!(
        trace_events
            .iter()
            .any(|e| matches!(e.kind, orchestrator_types::EventKind::Done { .. })),
        "block must emit a translatable RoleDone (EventKind::Done)"
    );

    let observed = calls.lock().expect("calls mutex").clone();
    cleanup(&mut conn, &brief_id.0, &role_name).await;

    // Only the recon pass ran; the write pass was skipped by the gate.
    assert_eq!(
        observed,
        vec![(Some(true), true)],
        "a blocked write pass must run the recon pass only; observed {observed:?}"
    );
    // The stored outcome is a terminal ReworkNeeded carrying a Blocker — the
    // FSM records one RoleDone(ReworkNeeded), never a silent ship.
    match outcome.verdict.kind {
        VerdictKind::ReworkNeeded { findings } => {
            assert_eq!(findings.len(), 1, "exactly one Blocker finding expected");
            assert_eq!(findings[0].severity, orchestrator_types::Severity::Blocker);
            assert_eq!(
                findings[0].message, "recon pass emitted no decision",
                "the Blocker message is the gate's block reason"
            );
        }
        other => panic!("blocked write pass must verdict ReworkNeeded, got {other:?}"),
    }
}
