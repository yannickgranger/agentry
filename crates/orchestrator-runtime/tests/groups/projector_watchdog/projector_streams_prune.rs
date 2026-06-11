//! #1393: `RedisStateProjector::write` prunes terminal briefs from the
//! projector stream-discovery set (`agentry:projector:streams`).
//!
//! The set is `sadd`-only at spawn (`spawner.rs` announce_spawn) and read every
//! projector tick via `smembers`; without pruning it grows to
//! O(all-briefs-ever) (SCARD hit 1215 in production, a ~300 HGET/s firehose
//! that stalled dispatch). Pruning on the terminal `:state` write — symmetric
//! to the spawn `sadd` — bounds the tick to active (non-terminal) briefs while
//! leaving the projector's `smembers` + single-field cursor `hget` loop
//! untouched.
//!
//! Live-Redis: gated on `AGENTRY_REDIS__URL` with an early-return guard so the
//! workspace-wide `cargo test` pass stays green without a Redis dependency. Do
//! NOT add `#[ignore]` — the env-var early-return is the correct pattern (#754).

use orchestrator_runtime::lifecycle_ports::StateProjector;
use orchestrator_runtime::lifecycle_redis::RedisStateProjector;
// Import the production const — asserting against a local literal copy would
// be a test-side split-brain (a key rename would silently pass).
use orchestrator_runtime::projector::{prune_terminal_streams, STREAMS_SET_KEY};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, RetryBudget};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{now, BriefId};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::BTreeMap;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

async fn cleanup(conn: &mut ConnectionManager, brief_id: &str) {
    for suffix in ["state", "state_log", "state_projector_cursor"] {
        let _: redis::RedisResult<()> =
            conn.del(format!("agentry:brief:{brief_id}:{suffix}")).await;
    }
    let _: redis::RedisResult<()> = conn.srem(STREAMS_SET_KEY, brief_id).await;
}

fn walking_record(brief_id: &BriefId) -> BriefStateRecord {
    BriefStateRecord {
        brief_id: brief_id.clone(),
        state: BriefState::Walking {
            node_id: NodeId("test-node".to_string()),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry: RetryBudget { attempt: 1, max: 3 },
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    }
}

#[tokio::test]
async fn terminal_write_prunes_brief_from_streams_set_but_non_terminal_keeps_it() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let brief_id_str = "brf_test_streams_prune_1393";
    let brief_id = BriefId(brief_id_str.to_string());

    let mut conn = open_conn(&url).await;
    cleanup(&mut conn, brief_id_str).await;

    // Simulate the spawner announce: the brief is in the projector streams set.
    let _: () = conn
        .sadd(STREAMS_SET_KEY, brief_id_str)
        .await
        .expect("sadd brief to streams set");

    let mut projector = RedisStateProjector::new(open_conn(&url).await, brief_id.clone());

    // 1. A non-terminal (walking) write MUST leave the membership intact — the
    //    brief is still active and the projector must keep reading its trace.
    projector
        .write(&walking_record(&brief_id), "step-1")
        .await
        .expect("walking write");
    let present: bool = conn
        .sismember(STREAMS_SET_KEY, brief_id_str)
        .await
        .expect("sismember after walking");
    assert!(
        present,
        "a non-terminal write must NOT prune the brief from {STREAMS_SET_KEY}"
    );

    // 2. A terminal (shipped) write MUST prune the brief — the projector tick
    //    is then bounded by active briefs, not all-briefs-ever (#1393).
    let shipped = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: BriefState::Shipped,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    projector
        .write(&shipped, "step-2")
        .await
        .expect("shipped write");
    let still_present: bool = conn
        .sismember(STREAMS_SET_KEY, brief_id_str)
        .await
        .expect("sismember after shipped");
    assert!(
        !still_present,
        "a terminal (shipped) write MUST prune the brief from {STREAMS_SET_KEY} \
         so the projector tick stays O(active) — append-only-set regression (#1393)"
    );

    cleanup(&mut conn, brief_id_str).await;
}

#[tokio::test]
async fn startup_prune_sheds_terminal_keeps_active_and_ghost() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let active = "brf_test_prune_active_1393";
    let terminal = "brf_test_prune_terminal_1393";
    let ghost = "brf_test_prune_ghost_1393"; // in the set, no :state yet (just-spawned shape)

    let mut conn = open_conn(&url).await;
    for b in [active, terminal, ghost] {
        cleanup(&mut conn, b).await;
    }

    // Seed the set with all three (simulate three announced spawns).
    let _: () = conn
        .sadd(STREAMS_SET_KEY, &[active, terminal, ghost][..])
        .await
        .expect("sadd three briefs");

    // active → walking :state ; terminal → shipped :state ; ghost → no :state.
    let active_json = serde_json::to_string(&walking_record(&BriefId(active.to_string())))
        .expect("serialize walking");
    let _: () = conn
        .set(format!("agentry:brief:{active}:state"), active_json)
        .await
        .expect("set active :state");
    let terminal_rec = BriefStateRecord {
        brief_id: BriefId(terminal.to_string()),
        state: BriefState::Shipped,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let _: () = conn
        .set(
            format!("agentry:brief:{terminal}:state"),
            serde_json::to_string(&terminal_rec).expect("serialize shipped"),
        )
        .await
        .expect("set terminal :state");

    let pruned = prune_terminal_streams(&mut conn)
        .await
        .expect("prune_terminal_streams");
    assert!(
        pruned >= 1,
        "at least the one terminal brief must be pruned, got {pruned}"
    );

    let active_present: bool = conn
        .sismember(STREAMS_SET_KEY, active)
        .await
        .expect("sismember active");
    let terminal_present: bool = conn
        .sismember(STREAMS_SET_KEY, terminal)
        .await
        .expect("sismember terminal");
    let ghost_present: bool = conn
        .sismember(STREAMS_SET_KEY, ghost)
        .await
        .expect("sismember ghost");

    assert!(active_present, "active (walking) brief MUST be kept");
    assert!(
        !terminal_present,
        "terminal (shipped) brief MUST be pruned by the startup backlog sweep (#1393)"
    );
    assert!(
        ghost_present,
        "ghost (no :state) brief MUST be kept — likely just-spawned; never evict an unconfirmed brief"
    );

    for b in [active, terminal, ghost] {
        cleanup(&mut conn, b).await;
    }
}
