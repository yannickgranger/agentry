//! Regression tests for dispatch-on-landing membership discrimination
//! (#1852 R2).
//!
//! Two invariants pinned here:
//!
//! 1. **Unregistered child — records nothing, composes nothing.** A
//!    terminal for a brief whose id is absent from the parent meta's
//!    `children_pending` set records nothing and composes nothing.
//!    The membership signal is the SREM removal count: zero means the
//!    brief was never a registered child. Without this guard an absent
//!    pending set returns SCARD 0 and the DOL triggers
//!    `on_all_children_resolved`, producing a contradictory second
//!    verdict for a parent that already emitted its own — the
//!    brf_work_1787b2 incident: parent shipped 17:48:41, rebaser child
//!    failed 17:48:48, DOL emitted a second meta verdict `Failed`.
//!
//! 2. **Already-emitted refusal.** `compose_meta_verdict` refuses to
//!    emit when the brief's canonical `verdict_emitted` flag is already
//!    set. The DOL-internal SETNX claim key (`meta_verdict:emitted`)
//!    is NOT the sole authority — a brief whose lifecycle already
//!    emitted a terminal verdict must not receive a second one from the
//!    compose path (orchestration.md ## DispatchOnLanding
//!    "canonical-terminal-flag" paragraph; brief_lifecycle.md owns the
//!    flag).
//!
//! Live-Redis: gate on `AGENTRY_TEST_REDIS_URL` (default
//! `redis://127.0.0.1:6380`). Marked `#[ignore]` so the workspace-wide
//! `cargo test` pass does not require Redis.
//!
//! Run both tests with:
//! `cargo test --package orchestrator-runtime --test misc_domain \
//!     dol_membership -- --ignored`

use orchestrator_infra::redis_io::{connect, STREAM_VERDICTS};
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::daemon::compose_meta_verdict;
use orchestrator_runtime::dispatch_on_landing::dol_on_brief_terminal;
use orchestrator_runtime::lifecycle_redis::RedisDolAdapter;
use orchestrator_types::{
    now, Brief, BriefId, Budget, EscalationMode, Verdict, VerdictKind, VersionedRef,
};
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// Unique id for test isolation; nanos since epoch keeps runs non-colliding.
fn unique_id(prefix: &str) -> String {
    format!(
        "brf_test_dol_{}_{}",
        prefix,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    )
}

/// Count entries in `STREAM_VERDICTS` whose `verdict` field deserialises to
/// a `Verdict` with `brief.0 == target_id`. Safe under parallel `--ignored`
/// execution because other tests emit verdicts for distinct ids.
async fn count_verdicts_for(conn: &mut redis::aio::ConnectionManager, target_id: &str) -> usize {
    let rev: redis::streams::StreamRangeReply = conn
        .xrevrange_count(STREAM_VERDICTS, "+", "-", 1000u64)
        .await
        .expect("xrevrange for count");
    rev.ids
        .iter()
        .filter(|entry| {
            entry
                .map
                .get("verdict")
                .and_then(|v| match v {
                    redis::Value::BulkString(b) => std::str::from_utf8(b).ok().map(String::from),
                    redis::Value::SimpleString(s) => Some(s.clone()),
                    _ => None,
                })
                .and_then(|body| serde_json::from_str::<Verdict>(&body).ok())
                .map(|v| v.brief.0 == target_id)
                .unwrap_or(false)
        })
        .count()
}

/// Build a child Brief whose `parent_brief` points to `parent_id`. The brief
/// carries no `verifies_brief_id` payload so DOL treats it as a plain child,
/// not a verifier.
fn child_brief_of(child_id: &str, parent_id: &str) -> Brief {
    Brief {
        id: BriefId(child_id.to_string()),
        project: None,
        topology: VersionedRef::new("test-team", 1),
        payload: serde_json::json!({}),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::default(),
        parent_brief: Some(BriefId(parent_id.to_string())),
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "dol_membership_test".to_string(),
        submitted_at: now(),
    }
}

/// A brief whose `parent_brief` is absent from the parent meta's
/// `children_pending` set must not trigger composition and must produce
/// no verdict for the parent.
///
/// Incident reproduced: brf_work_1787b2 (ordinary FSM brief) shipped at
/// 17:48:41; its rebaser child failed at 17:48:48; the child's terminal
/// found an absent `children_pending` set (parent was never a DOL meta),
/// read SCARD 0 as "last sibling resolved", and emitted a second `Failed`
/// meta verdict for the already-shipped parent. This test pins the fix:
/// SREM returning 0 means the child was never registered — record nothing,
/// compose nothing.
#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dol_unregistered_child_composes_nothing() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");

    let parent_id = unique_id("parent");
    let child_id = unique_id("child");

    // No children_pending set is seeded for parent_id — the child was
    // never registered as a DOL child (mirrors the rebaser-child scenario).
    let child_brief = child_brief_of(&child_id, &parent_id);

    let baseline = count_verdicts_for(&mut conn, &parent_id).await;

    let mut dol = RedisDolAdapter::new(conn.clone());
    dol_on_brief_terminal(&mut conn, &child_brief, &VerdictKind::Failed, &mut dol)
        .await
        .expect("dol_on_brief_terminal must return Ok(()) for unregistered child");

    let after = count_verdicts_for(&mut conn, &parent_id).await;
    assert_eq!(
        after, baseline,
        "an unregistered child's terminal must not add any verdict for the parent (got {after} verdict(s), expected {baseline})"
    );

    // Cleanup: defensive DEL on any keys that might have been written.
    // These are no-ops if the fix is correct and nothing was written.
    let _: redis::RedisResult<()> = conn
        .del(format!("agentry:brief:{parent_id}:children_verdicts"))
        .await;
    let _: redis::RedisResult<()> = conn
        .del(format!("agentry:brief:{parent_id}:children_pending"))
        .await;
    let _: redis::RedisResult<()> = conn
        .del(format!("agentry:meta_verdict:emitted:{parent_id}"))
        .await;
}

/// `compose_meta_verdict` must refuse to emit when the brief's canonical
/// `verdict_emitted` flag is already set, regardless of whether the DOL
/// internal claim key has been set.
///
/// Without this guard, the DOL SETNX claim key (`meta_verdict:emitted`) is
/// the sole barrier. A brief whose lifecycle emitted a verdict via
/// `emit_terminal_verdict` — setting `verdict_emitted` — can still be
/// composed a second time by DOL when a late child terminal arrives (the
/// split-brain scenario described in orchestration.md ## DispatchOnLanding
/// "canonical-terminal-flag" paragraph).
#[tokio::test(flavor = "current_thread")]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dol_compose_refused_when_verdict_emitted_flag_set() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");

    let meta_id = unique_id("meta");
    let verdicts_key = format!("agentry:brief:{meta_id}:children_verdicts");
    let pending_key = format!("agentry:brief:{meta_id}:children_pending");
    let verifier_pending_key = format!("agentry:brief:{meta_id}:verifier_pending");
    let verifier_verdict_key = format!("agentry:brief:{meta_id}:verifier_verdict");
    let xadd_emitted_key = format!("agentry:meta_verdict:emitted:{meta_id}");
    let verdict_emitted_key = format!("agentry:brief:{meta_id}:verdict_emitted");

    // Seed one Shipped child so compose_verdict_parts would produce Shipped
    // if allowed to proceed.
    let child = Verdict::new(BriefId(format!("{meta_id}_child")), VerdictKind::Shipped);
    let child_json = serde_json::to_string(&child).expect("serialize child");
    let _: () = conn
        .rpush(&verdicts_key, child_json)
        .await
        .expect("seed children_verdicts");

    // Pre-set the canonical verdict_emitted flag — simulates the lifecycle
    // already having emitted a terminal verdict for this brief.
    let _: () = conn
        .set_ex(&verdict_emitted_key, "1", 86400u64)
        .await
        .expect("set verdict_emitted flag");

    let baseline = count_verdicts_for(&mut conn, &meta_id).await;

    let mut dol = RedisDolAdapter::new(conn.clone());
    compose_meta_verdict(&mut conn, &meta_id, &mut dol)
        .await
        .expect("compose_meta_verdict must return Ok(()) — refusal is not an error");

    let after = count_verdicts_for(&mut conn, &meta_id).await;
    assert_eq!(
        after, baseline,
        "compose_meta_verdict must NOT emit when verdict_emitted flag is already set \
         (got {after} verdict(s) added, expected 0 new)"
    );

    // Cleanup.
    let _: () = conn
        .del(&verdict_emitted_key)
        .await
        .expect("cleanup verdict_emitted");
    let _: () = conn.del(&verdicts_key).await.expect("cleanup verdicts");
    let _: () = conn.del(&pending_key).await.expect("cleanup pending");
    let _: () = conn
        .del(&verifier_pending_key)
        .await
        .expect("cleanup verifier_pending");
    let _: () = conn
        .del(&verifier_verdict_key)
        .await
        .expect("cleanup verifier_verdict");
    let _: () = conn.del(&xadd_emitted_key).await.expect("cleanup marker");
}
