//! Public-surface tests for the orchestrator daemon.
//!
//! `daemon.rs`'s prior inline tests exercised private helpers and
//! state-machine internals: `inbound_satisfied`, `downstream_subdag`,
//! `resolve_rework_target`, `mint_permit`, `next_brief_paths`,
//! `load_next_brief`, `collect_chain_paths`, `compose_verdict_parts`,
//! `compose_meta_verdict`, and `handle_brief`. The migration recipe forbids
//! promoting their visibility, so most of those tests are dropped — the
//! behaviours they covered are exercised end-to-end by the existing
//! integration suite: `dispatch_concurrency_cap`,
//! `integration_role_loader_malformed`, `integration_transcript_capture`,
//! `integration_workspace_lifecycle`, and `transcript_parsing`.
//!
//! Exception: `compose_meta_verdict` was promoted to `pub` so the
//! XADD-idempotency gate against `agentry:meta_verdict:emitted:<meta_id>`
//! can be pinned by a live-Redis test (A7v3 reproducer pattern). The DOL
//! terminal-handler is the call site that re-enters this function, so the
//! gate must hold or the operator sees duplicate meta-verdicts on
//! `agentry:verdicts`.

use orchestrator_infra::redis_io::{connect, STREAM_VERDICTS};
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::daemon::compose_meta_verdict;
use orchestrator_runtime::lifecycle_redis::RedisDolAdapter;
use orchestrator_runtime::orchestration_ports::{DolEmitPort, EmitGuardOutcome};
use orchestrator_types::{BriefId, FindingOrigin, ReviewFinding, Severity, Verdict, VerdictKind};
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// Count the number of entries in `STREAM_VERDICTS` whose `verdict` field
/// deserializes to a `Verdict` with `brief.0 == meta_id`. Safe under
/// parallel `--ignored` execution because co-resident XADD calls emit
/// verdicts with different `brief` ids and are invisible to this filter.
async fn count_verdicts_for(conn: &mut redis::aio::ConnectionManager, meta_id: &str) -> usize {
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
                .map(|v| v.brief.0 == meta_id)
                .unwrap_or(false)
        })
        .count()
}

fn meta_slug() -> String {
    format!(
        "brf_test_meta_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

/// A second call to `compose_meta_verdict` for the same `meta_id` must
/// be silenced by the SETNX gate on `agentry:meta_verdict:emitted:<meta_id>`.
/// Without the gate, concurrent DOL terminal callbacks have been observed
/// re-entering the composer (A7v3 reproducer), so XLEN would jump by 2.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn compose_meta_verdict_xadd_gate_silences_second_call() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let meta_id = meta_slug();

    let verdicts_key = format!("agentry:brief:{meta_id}:children_verdicts");
    let pending_key = format!("agentry:brief:{meta_id}:children_pending");
    let verifier_pending_key = format!("agentry:brief:{meta_id}:verifier_pending");
    let verifier_verdict_key = format!("agentry:brief:{meta_id}:verifier_verdict");
    let xadd_emitted_key = format!("agentry:meta_verdict:emitted:{meta_id}");

    // One Shipped child so compose_verdict_parts produces a Shipped meta.
    let child = Verdict::new(BriefId(format!("{meta_id}_child")), VerdictKind::Shipped);
    let child_json = serde_json::to_string(&child).expect("serialize child");
    let _: () = conn
        .rpush(&verdicts_key, child_json)
        .await
        .expect("seed children_verdicts");

    let mut dol = RedisDolAdapter::new(conn.clone());
    compose_meta_verdict(&mut conn, &meta_id, &mut dol)
        .await
        .expect("first compose");
    // Count entries scoped to our unique meta_id — safe under parallel
    // --ignored execution because co-resident XADD calls use different ids.
    let after_first = count_verdicts_for(&mut conn, &meta_id).await;

    compose_meta_verdict(&mut conn, &meta_id, &mut dol)
        .await
        .expect("second compose");
    let after_second = count_verdicts_for(&mut conn, &meta_id).await;

    assert_eq!(
        after_first,
        1,
        "first compose must XADD exactly one meta verdict"
    );
    assert_eq!(
        after_second,
        1,
        "second compose for the same meta_id must be silenced by the SETNX gate"
    );

    // Cleanup: the marker key intentionally has a 24h TTL; we drop it
    // explicitly here so per-test runs don't pile up. The other helper
    // keys are deleted by the first compose's cleanup block — DEL on a
    // missing key is a no-op so we can issue them defensively.
    let _: () = conn.del(&xadd_emitted_key).await.expect("cleanup marker");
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
}

/// #1038 fence: the atomic SETNX-then-XADD via `LUA_DOL_EMIT_ATOMIC`
/// must (a) emit the verdict and return `FirstClaim` carrying the new
/// XADD stream id on the first call, (b) silence subsequent calls
/// with `AlreadyClaimed` and NOT XADD again. The pre-#1038 shape ran
/// SETNX and XADD as distinct round trips, leaving a window where a
/// crash between them lost the verdict; the Lua EVAL form closes it.
/// This test pins the contract at the trait surface rather than via
/// `compose_meta_verdict` so the atomicity invariant is verifiable
/// independent of the composer's read-side queries.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dol_atomic_emit_first_claim_emits_then_silences() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let meta_id = meta_slug();
    let claim_key = format!("agentry:meta_verdict:emitted:{meta_id}");

    let verdict = Verdict::new(BriefId(meta_id.clone()), VerdictKind::Shipped);

    let mut dol = RedisDolAdapter::new(conn.clone());
    let first = dol
        .try_emit_meta_verdict(&meta_id, &verdict)
        .await
        .expect("first try_emit");
    // Count scoped to our unique meta_id — safe under parallel --ignored execution.
    let after_first = count_verdicts_for(&mut conn, &meta_id).await;

    let stream_id = match first {
        EmitGuardOutcome::FirstClaim { verdict_stream_id } => verdict_stream_id,
        EmitGuardOutcome::AlreadyClaimed => panic!("first call must FirstClaim"),
    };
    assert!(
        !stream_id.is_empty(),
        "FirstClaim must carry a non-empty XADD stream id"
    );
    assert!(
        stream_id.contains('-'),
        "stream id must match `<ms>-<seq>` shape; got {stream_id:?}"
    );
    assert_eq!(
        after_first,
        1,
        "first try_emit must XADD exactly one meta verdict"
    );

    let second = dol
        .try_emit_meta_verdict(&meta_id, &verdict)
        .await
        .expect("second try_emit");
    let after_second = count_verdicts_for(&mut conn, &meta_id).await;

    assert!(
        matches!(second, EmitGuardOutcome::AlreadyClaimed),
        "second try_emit for the same meta_id must AlreadyClaimed; got {second:?}"
    );
    assert_eq!(
        after_second,
        1,
        "second try_emit must NOT XADD a second verdict"
    );

    let _: () = conn.del(&claim_key).await.expect("cleanup marker");
}

/// #1038 NOSCRIPT recovery: when Redis flushes its script cache
/// between an adapter's `SCRIPT LOAD` and a later `EVALSHA`, the
/// adapter must transparently reload the script and complete the
/// call. The pre-recovery shape would surface NOSCRIPT as a
/// `DolError::Backend` and kill `compose_meta_verdict` for that
/// brief. This test forces the recovery path by running `SCRIPT
/// FLUSH` between two calls on the same adapter instance.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dol_atomic_emit_recovers_after_script_flush() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let meta_id_a = meta_slug();
    let meta_id_b = format!("{}_b", meta_id_a);
    let claim_a = format!("agentry:meta_verdict:emitted:{meta_id_a}");
    let claim_b = format!("agentry:meta_verdict:emitted:{meta_id_b}");

    let verdict_a = Verdict::new(BriefId(meta_id_a.clone()), VerdictKind::Shipped);
    let verdict_b = Verdict::new(BriefId(meta_id_b.clone()), VerdictKind::Shipped);

    let mut dol = RedisDolAdapter::new(conn.clone());

    // First call populates the lua_emit_sha cache.
    let first = dol
        .try_emit_meta_verdict(&meta_id_a, &verdict_a)
        .await
        .expect("first try_emit (warms cache)");
    assert!(
        matches!(first, EmitGuardOutcome::FirstClaim { .. }),
        "first call must FirstClaim"
    );

    // Flush the server-side script cache. The adapter's cached SHA
    // is now stale; the next EVALSHA returns NOSCRIPT.
    let _: () = redis::cmd("SCRIPT")
        .arg("FLUSH")
        .query_async(&mut conn)
        .await
        .expect("SCRIPT FLUSH");

    // Second call on a DIFFERENT meta_id must transparently recover:
    // detect NOSCRIPT, clear the cached SHA, reload the script, and
    // complete the call successfully.
    let second = dol
        .try_emit_meta_verdict(&meta_id_b, &verdict_b)
        .await
        .expect("second try_emit must recover from NOSCRIPT");
    assert!(
        matches!(second, EmitGuardOutcome::FirstClaim { .. }),
        "post-flush call on fresh meta_id must FirstClaim (not Backend(NOSCRIPT))"
    );

    let _: () = conn.del(&claim_a).await.expect("cleanup marker a");
    let _: () = conn.del(&claim_b).await.expect("cleanup marker b");
}

/// #311 fence: when the verifier's verdict is `ReworkNeeded` whose
/// findings all have empty `message`, `requirements`, and `prohibitions`,
/// the daemon must downgrade the published meta verdict to `Shipped`
/// rather than emit `ReworkNeeded` and drain the rework retry budget.
/// Belt + suspenders alongside the reviewer-side fence in
/// `agentry_role_runtime::drop_empty_blocker_findings`.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn compose_meta_verdict_downgrades_empty_rework_to_shipped() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let meta_id = meta_slug();

    let verdicts_key = format!("agentry:brief:{meta_id}:children_verdicts");
    let pending_key = format!("agentry:brief:{meta_id}:children_pending");
    let verifier_pending_key = format!("agentry:brief:{meta_id}:verifier_pending");
    let verifier_verdict_key = format!("agentry:brief:{meta_id}:verifier_verdict");
    let xadd_emitted_key = format!("agentry:meta_verdict:emitted:{meta_id}");

    let child = Verdict::new(BriefId(format!("{meta_id}_child")), VerdictKind::Shipped);
    let child_json = serde_json::to_string(&child).expect("serialize child");
    let _: () = conn
        .rpush(&verdicts_key, child_json)
        .await
        .expect("seed children_verdicts");

    let empty_finding = ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Model {
            reviewer_agent_id: "agt-test".into(),
        },
        category: "other".into(),
        message: String::new(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    };
    let verifier = Verdict::new(
        BriefId(format!("{meta_id}_verifier")),
        VerdictKind::ReworkNeeded {
            findings: vec![empty_finding],
        },
    );
    let verifier_json = serde_json::to_string(&verifier).expect("serialize verifier");
    let _: () = conn
        .set(&verifier_verdict_key, verifier_json)
        .await
        .expect("seed verifier verdict");

    let mut dol = RedisDolAdapter::new(conn.clone());
    compose_meta_verdict(&mut conn, &meta_id, &mut dol)
        .await
        .expect("compose");

    let rev: redis::streams::StreamRangeReply = conn
        .xrevrange_count(STREAM_VERDICTS, "+", "-", 16)
        .await
        .expect("xrevrange");
    let published = rev
        .ids
        .iter()
        .find_map(|entry| {
            let body = entry.map.get("verdict").and_then(|v| match v {
                redis::Value::BulkString(b) => std::str::from_utf8(b).ok().map(String::from),
                redis::Value::SimpleString(s) => Some(s.clone()),
                _ => None,
            })?;
            let v: Verdict = serde_json::from_str(&body).ok()?;
            (v.brief.0 == meta_id).then_some(v)
        })
        .expect("our meta verdict was XADDed");

    assert!(
        matches!(published.kind, VerdictKind::Shipped),
        "all-empty findings must downgrade ReworkNeeded -> Shipped (got {:?})",
        published.kind
    );

    let _: () = conn.del(&xadd_emitted_key).await.expect("cleanup marker");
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
}
