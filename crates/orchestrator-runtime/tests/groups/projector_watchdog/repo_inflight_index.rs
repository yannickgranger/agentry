//! Repo in-flight index (`agentry:repo:{slug}:inflight`) tests.
//!
//! Two behaviors covered:
//!
//! 1. **Pure key-derivation** (no redis): asserts `projector::repo_inflight_key`
//!    applied to a parsed `TargetRepo` produces the canonical key form.
//!
//! 2. **Wiring** (live Redis): mirrors the `projector_streams_prune` wiring
//!    test — seeds the set manually (simulating `announce_spawn`), writes a
//!    terminal `Shipped` state via `RedisStateProjector`, and asserts the brief
//!    is removed from the repo in-flight set.
//!
//! Live-Redis: gated on `AGENTRY_REDIS__URL` with an early-return guard so the
//! workspace-wide `cargo test` pass stays green without a Redis dependency.
//! Do NOT add `#[ignore]` — the env-var early-return is the correct pattern (#754).

use orchestrator_runtime::lifecycle_ports::StateProjector;
use orchestrator_runtime::lifecycle_redis::RedisStateProjector;
use orchestrator_observe::projector::repo_inflight_key;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord};
use orchestrator_types::{now, Brief, BriefId, Budget, EscalationMode, TargetRepo, VersionedRef};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::str::FromStr;

// --- pure test, no redis -------------------------------------------------------

#[test]
fn repo_inflight_key_matches_slug_form() {
    let repo = TargetRepo::from_str("yg/agentry").expect("parse yg/agentry");
    assert_eq!(
        repo_inflight_key(&repo.slug()),
        "agentry:repo:yg_agentry:inflight",
        "INV-brief_state_stream-repo-inflight-index: key must be agentry:repo:<slug>:inflight"
    );
}

// --- redis-gated wiring tests --------------------------------------------------

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

fn make_brief_with_repo(id: &str) -> Brief {
    Brief {
        id: BriefId(id.into()),
        project: None,
        topology: VersionedRef::new("zz-test-topo", 1),
        payload: serde_json::json!({"target_repo": "yg/agentry"}),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::default(),
        parent_brief: None,
        cohort_labels: vec![],
        redeploy_required: vec![],
        submitted_by: "test".into(),
        submitted_at: now(),
    }
}

async fn cleanup(conn: &mut ConnectionManager, brief_id: &str, inflight_key: &str) {
    for suffix in ["state", "state_log", "state_projector_cursor", "body"] {
        let _: redis::RedisResult<()> =
            conn.del(format!("agentry:brief:{brief_id}:{suffix}")).await;
    }
    let _: redis::RedisResult<()> = conn.srem(inflight_key, brief_id).await;
}

#[tokio::test]
async fn terminal_write_removes_brief_from_repo_inflight_set() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let brief_id_str = "brf_test_repo_inflight_srem";
    let brief_id = BriefId(brief_id_str.to_string());
    let repo = TargetRepo::from_str("yg/agentry").expect("parse");
    let key = repo_inflight_key(&repo.slug());

    let mut conn = open_conn(&url).await;
    cleanup(&mut conn, brief_id_str, &key).await;

    // Store the brief body so `srem_repo_inflight` can read the target_repo.
    let brief = make_brief_with_repo(brief_id_str);
    let body_json = serde_json::to_string(&brief).expect("serialize");
    let _: () = conn
        .set(format!("agentry:brief:{brief_id_str}:body"), &body_json)
        .await
        .expect("set body key");

    // Seed the repo in-flight set (mirrors the announce_spawn sadd).
    let _: () = conn
        .sadd(&key, brief_id_str)
        .await
        .expect("sadd brief to repo inflight set");

    let present_before: bool = conn
        .sismember(&key, brief_id_str)
        .await
        .expect("sismember before write");
    assert!(
        present_before,
        "brief must be in the repo inflight set before the terminal write"
    );

    // Write terminal (Shipped) state — this triggers srem_repo_inflight.
    let mut projector = RedisStateProjector::new(open_conn(&url).await, brief_id.clone());
    let shipped = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: BriefState::Shipped,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    projector
        .write(&shipped, "step-1")
        .await
        .expect("terminal write");

    let present_after: bool = conn
        .sismember(&key, brief_id_str)
        .await
        .expect("sismember after write");
    assert!(
        !present_after,
        "a terminal (Shipped) write MUST remove the brief from {} \
         (INV-brief_state_stream-repo-inflight-index)",
        key
    );

    cleanup(&mut conn, brief_id_str, &key).await;
}
