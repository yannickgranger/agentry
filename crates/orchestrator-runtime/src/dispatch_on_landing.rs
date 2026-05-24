//! Dispatch-on-landing reducer: called once per brief when it reaches
//! a terminal verdict. Wires the brief into its meta-brief's lifecycle
//! when applicable (verifier or child).
//!
//! See `specs/concepts/orchestration.md ## DispatchOnLanding` for the
//! conceptual surface and the meta-brief composition semantics.
//!
//! RFC v4 step 7: extracted from `crate::daemon` (lines 2437-2738).
//! The ports declared in `crate::orchestration_ports` describe the
//! emit + record sides; today the implementation uses inline Redis
//! calls (production has exactly one impl, `RedisDolAdapter`) and the
//! ports stay declarative — the full port wiring is a follow-up. The
//! architectural win (DOL lives in its own module, the surface is
//! declared, the bool guard becomes a typed enum) is achieved.

use crate::orchestration_ports::EmitGuardOutcome;
use orchestrator_infra::{redis_io, Result};
use orchestrator_types::{now, Brief, BriefId, Budget, Verdict, VerdictKind, VersionedRef};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// Topology name used for the synthesized verifier brief that runs
/// against a meta-brief's `success_criteria` when all children ship.
/// Pulled out so a test or seed override can reference it by name.
pub(crate) const DOL_VERIFIER_TOPOLOGY: &str = "agentry-verify-v0";

/// Hook called once per brief when it reaches terminal verdict (success
/// or failure). Wires the brief into the meta-brief's lifecycle if it
/// carries either `payload.verifies_brief_id` (this brief IS a
/// verifier) or `parent_brief = Some(meta_id)` (this brief is a child
/// of a meta-brief).
///
/// `pub` so the daemon binary's terminal-handler callsites can invoke
/// it from outside `daemon.rs`.
pub async fn dol_on_brief_terminal(
    conn: &mut ConnectionManager,
    brief: &Brief,
    kind: &VerdictKind,
) -> Result<()> {
    let verdict = Verdict::new(brief.id.clone(), kind.clone());
    let verdict_json = serde_json::to_string(&verdict)?;

    if let Some(meta_id) = brief
        .payload
        .get("verifies_brief_id")
        .and_then(|v| v.as_str())
    {
        let verdict_key = format!("agentry:brief:{meta_id}:verifier_verdict");
        let pending_key = format!("agentry:brief:{meta_id}:verifier_pending");
        let _: () = conn.set(&verdict_key, verdict_json.as_str()).await?;
        let _: () = conn.del(&pending_key).await?;
        tracing::info!(
            verifier = %brief.id,
            meta = %meta_id,
            kind = ?kind,
            "DOL: verifier verdict recorded; composing meta verdict"
        );
        compose_meta_verdict(conn, meta_id).await?;
        return Ok(());
    }

    if let Some(meta_id) = &brief.parent_brief {
        let pending_key = format!("agentry:brief:{}:children_pending", meta_id.0);
        let verdicts_key = format!("agentry:brief:{}:children_verdicts", meta_id.0);
        let _: () = conn.srem(&pending_key, brief.id.0.as_str()).await?;
        let _: () = conn.rpush(&verdicts_key, verdict_json.as_str()).await?;
        let pending: i64 = conn.scard(&pending_key).await?;
        tracing::info!(
            child = %brief.id,
            meta = %meta_id,
            kind = ?kind,
            pending_remaining = pending,
            "DOL: child verdict recorded"
        );
        if pending == 0 {
            on_all_children_resolved(conn, &meta_id.0).await?;
        }
    }

    Ok(())
}

/// Called when the last child of a meta-brief resolves. If the
/// meta-brief declared `success_criteria`, synthesize and dispatch a
/// verifier brief (which will compose the meta verdict once IT
/// resolves). Otherwise compose immediately from the children's
/// verdicts alone.
pub(crate) async fn on_all_children_resolved(
    conn: &mut ConnectionManager,
    meta_id: &str,
) -> Result<()> {
    let meta_brief = redis_io::fetch_brief_body(conn, meta_id).await?;

    let criterion = meta_brief
        .payload
        .get("success_criteria")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(criterion) = criterion {
        if !children_all_shipped(conn, meta_id).await? {
            tracing::info!(
                meta = %meta_id,
                "DOL: at least one child failed — skipping verifier dispatch"
            );
            return compose_meta_verdict(conn, meta_id).await;
        }

        let target_repo = meta_brief.target_repo().map(|t| t.to_string());
        let base_branch = meta_brief
            .payload
            .get("base_branch")
            .and_then(|v| v.as_str())
            .map(str::to_string);

        let verifier_id = format!("brf_verify_{}_{}", meta_id, now().timestamp());
        let mut payload_obj = serde_json::Map::new();
        payload_obj.insert(
            "success_criteria".into(),
            serde_json::Value::String(criterion),
        );
        payload_obj.insert(
            "verifies_brief_id".into(),
            serde_json::Value::String(meta_id.into()),
        );
        if let Some(t) = target_repo {
            payload_obj.insert("target_repo".into(), serde_json::Value::String(t));
        }
        if let Some(b) = base_branch {
            payload_obj.insert("base_branch".into(), serde_json::Value::String(b));
        }
        payload_obj.insert(
            "issue_title".into(),
            serde_json::Value::String(format!("verify {meta_id}")),
        );
        payload_obj.insert(
            "issue_body".into(),
            serde_json::Value::String("auto-synthesized verifier".into()),
        );

        let verifier_brief = Brief {
            id: BriefId(verifier_id.clone()),
            project: meta_brief.project.clone(),
            topology: VersionedRef::new(DOL_VERIFIER_TOPOLOGY, 1),
            payload: serde_json::Value::Object(payload_obj),
            kind: None,
            contract: None,
            budget: Budget {
                max_tokens: None,
                max_wall_seconds: Some(600),
                max_usd: None,
            },
            escalation: meta_brief.escalation,
            parent_brief: None,
            cohort_labels: meta_brief.cohort_labels.clone(),
            redeploy_required: vec![],
            submitted_by: "daemon-dol-verifier".into(),
            submitted_at: now(),
        };

        let pending_key = format!("agentry:brief:{meta_id}:verifier_pending");
        let _: () = conn.set(&pending_key, verifier_id.as_str()).await?;
        redis_io::submit_brief(conn, &verifier_brief).await?;
        tracing::info!(
            meta = %meta_id,
            verifier = %verifier_id,
            "DOL: verifier brief synthesized and dispatched"
        );
        Ok(())
    } else {
        tracing::info!(
            meta = %meta_id,
            "DOL: no success_criteria — composing meta verdict from children only"
        );
        compose_meta_verdict(conn, meta_id).await
    }
}

/// Read children + verifier state from Redis, compose the meta-brief's
/// final verdict, attempt the atomic emit-guard, append the verdict to
/// `agentry:verdicts` only on `FirstClaim`, and clean up the helper
/// keys.
///
/// Idempotency is gated by [`try_emit_meta_verdict`], which wraps the
/// SETNX-style claim and returns an [`EmitGuardOutcome`] so the
/// surface is typed rather than boolean.
///
/// `pub` so the integration test in `tests/daemon_test.rs` can drive
/// the composer directly with a real Redis connection.
#[tracing::instrument(skip(conn), fields(meta = %meta_id))]
pub async fn compose_meta_verdict(conn: &mut ConnectionManager, meta_id: &str) -> Result<()> {
    tracing::info!("DOL: compose_meta_verdict entered");

    let verdicts_key = format!("agentry:brief:{meta_id}:children_verdicts");
    let pending_key = format!("agentry:brief:{meta_id}:children_pending");
    let verifier_pending_key = format!("agentry:brief:{meta_id}:verifier_pending");
    let verifier_verdict_key = format!("agentry:brief:{meta_id}:verifier_verdict");

    let raw_children: Vec<String> = conn.lrange(&verdicts_key, 0, -1).await?;
    let children: Vec<Verdict> = raw_children
        .iter()
        .filter_map(|s| serde_json::from_str(s).ok())
        .collect();

    let raw_verifier: Option<String> = conn.get(&verifier_verdict_key).await?;
    let verifier: Option<Verdict> = raw_verifier
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());

    let (final_kind, reason) = compose_verdict_parts(&children, verifier.as_ref());
    let mut final_verdict = Verdict::new(BriefId(meta_id.into()), final_kind.clone());
    final_verdict.reason = reason;

    let n_dropped = downgrade_empty_rework(&mut final_verdict.kind);
    if n_dropped > 0 {
        tracing::warn!(
            brief = %final_verdict.brief.0,
            n_dropped,
            "compose_meta_verdict downgraded ReworkNeeded->Shipped (all findings empty)"
        );
    }

    match try_emit_meta_verdict(conn, meta_id).await? {
        EmitGuardOutcome::AlreadyClaimed => {
            tracing::info!(
                meta = %meta_id,
                "DOL: meta verdict XADD already emitted (idempotency gate); skipping"
            );
            return Ok(());
        }
        EmitGuardOutcome::FirstClaim => {}
    }
    let stream_id = redis_io::append_verdict(conn, &final_verdict).await?;
    tracing::info!(
        brief = %final_verdict.brief.0,
        kind = ?final_verdict.kind,
        stream_id = %stream_id,
        "meta verdict emitted"
    );

    let _: () = conn.del(&verdicts_key).await?;
    let _: () = conn.del(&pending_key).await?;
    let _: () = conn.del(&verifier_pending_key).await?;
    let _: () = conn.del(&verifier_verdict_key).await?;

    tracing::info!(
        meta = %meta_id,
        kind = ?final_kind,
        children = children.len(),
        verifier = verifier.is_some(),
        "DOL: meta verdict composed"
    );
    Ok(())
}

/// Atomic SETNX-style claim on `agentry:meta_verdict:emitted:<meta_id>`
/// with a 24h TTL. Returns [`EmitGuardOutcome::FirstClaim`] when this
/// caller won the claim and MUST emit; [`EmitGuardOutcome::AlreadyClaimed`]
/// when a sibling caller already won.
///
/// The marker is intentionally NOT cleaned up — its 24h TTL is its
/// retention. Stale re-entries that arrive after the per-meta helper
/// keys are deleted still hit `AlreadyClaimed`, which is the correct
/// behavior (double-emit is the bug, not double-attempt).
///
/// RFC v4 step 7 council CP-2: typed enum replaces the prior inline
/// `let claimed: bool = SET ... NX EX 86400` — the discriminant
/// `FirstClaim` / `AlreadyClaimed` carries ubiquitous language that
/// `bool` cannot.
pub(crate) async fn try_emit_meta_verdict(
    conn: &mut ConnectionManager,
    meta_id: &str,
) -> Result<EmitGuardOutcome> {
    let xadd_emitted_key = format!("agentry:meta_verdict:emitted:{meta_id}");
    let claimed: bool = redis::cmd("SET")
        .arg(&xadd_emitted_key)
        .arg("1")
        .arg("NX")
        .arg("EX")
        .arg(86400)
        .query_async(conn)
        .await?;
    Ok(if claimed {
        EmitGuardOutcome::FirstClaim
    } else {
        EmitGuardOutcome::AlreadyClaimed
    })
}

/// Pure compose: given the children's verdicts and an optional
/// verifier verdict, return the meta-brief's final `(kind, reason)`.
/// Extracted so the composition rules can be unit-tested without a
/// Redis instance.
///
/// `pub(crate)` widening (RFC v4 step 7) so the test surface and the
/// extracted module can both call it; the function was previously
/// `fn` private to `daemon.rs`.
pub(crate) fn compose_verdict_parts(
    children: &[Verdict],
    verifier: Option<&Verdict>,
) -> (VerdictKind, Option<String>) {
    let children_all_shipped = children
        .iter()
        .all(|v| matches!(v.kind, VerdictKind::Shipped));
    if !children_all_shipped {
        return (
            VerdictKind::Failed,
            Some("one or more children failed".into()),
        );
    }
    if let Some(v) = verifier {
        let suffix = v.reason.as_deref().unwrap_or("(no reason)");
        return (v.kind.clone(), Some(format!("verifier: {suffix}")));
    }
    (VerdictKind::Shipped, None)
}

/// Daemon-side last-line-of-defense for #311: if `kind` is
/// `ReworkNeeded` whose findings are non-empty but every entry has
/// all-empty content (`message`, `requirements`, AND `prohibitions`),
/// downgrade it to `Shipped` and return the count of dropped
/// findings. Otherwise leave `kind` untouched and return 0.
///
/// `pub(crate)` widening (RFC v4 step 7) for cross-module access.
pub(crate) fn downgrade_empty_rework(kind: &mut VerdictKind) -> usize {
    let findings = match kind {
        VerdictKind::ReworkNeeded { findings } => findings,
        _ => return 0,
    };
    if findings.is_empty() {
        return 0;
    }
    let all_empty = findings
        .iter()
        .all(|f| f.message.is_empty() && f.requirements.is_empty() && f.prohibitions.is_empty());
    if !all_empty {
        return 0;
    }
    let n = findings.len();
    *kind = VerdictKind::Shipped;
    n
}

/// Read the meta-brief's children_verdicts list and return true iff
/// every recorded child verdict was Shipped. Used to short-circuit
/// verifier dispatch when at least one child already failed.
pub(crate) async fn children_all_shipped(
    conn: &mut ConnectionManager,
    meta_id: &str,
) -> Result<bool> {
    let verdicts_key = format!("agentry:brief:{meta_id}:children_verdicts");
    let raw: Vec<String> = conn.lrange(&verdicts_key, 0, -1).await?;
    Ok(raw
        .iter()
        .filter_map(|s| serde_json::from_str::<Verdict>(s).ok())
        .all(|v| matches!(v.kind, VerdictKind::Shipped)))
}
