//! Dispatch-on-landing reducer: called once per brief when it reaches
//! a terminal verdict. Wires the brief into its meta-brief's lifecycle
//! when applicable (verifier or child).
//!
//! See `specs/concepts/orchestration.md ## DispatchOnLanding` for the
//! conceptual surface and the meta-brief composition semantics.
//!
//! RFC v4 step 7: extracted from `crate::daemon` (lines 2437-2738).
//! Write-side state mutations (verifier verdict SET+DEL, child
//! SREM+RPUSH+SCARD, meta verdict claim+XADD+cleanup) route through
//! the [`DolEmitPort`] + [`DolRecordPort`] surfaces declared in
//! `crate::orchestration_ports`; the production
//! [`crate::lifecycle_redis::RedisDolAdapter`] satisfies both.
//! Read-side queries (children_verdicts list, verifier_verdict key,
//! brief-body fetch for success_criteria) and verifier-brief XADD stay
//! on the raw `ConnectionManager` because they are bounded-context
//! concerns of brief-substrate / orchestration that the DOL ports do
//! not (and currently do not need to) cover.

use crate::orchestration_ports::{dol_to_infra, DolEmitPort, DolRecordPort, EmitGuardOutcome};
use orchestrator_infra::{redis_io, Result};
use orchestrator_types::{now, Brief, BriefId, Budget, Verdict, VerdictKind, VersionedRef};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// Marker type that anchors the `orchestration.md ## DispatchOnLanding`
/// spec H2 against this module's reducer. The actual reducer entry
/// points are the free `pub async fn` items below
/// ([`dol_on_brief_terminal`] / [`compose_meta_verdict`] /
/// [`on_all_children_resolved`] / [`compose_verdict_parts`] /
/// [`downgrade_empty_rework`] / [`children_all_shipped`]); the marker
/// exists so graph-specs equivalence can resolve the H2 to a pub
/// item.
///
/// `#[allow(dead_code)]` is the council-ratified post-review P5c
/// signal that this marker has no production caller by design — the
/// spec at `orchestration.md ## DispatchOnLanding` documents the
/// transitional anchor pattern (council 4-0 P3a + 2-2-P5c-resolved
/// pattern, 2026-05-24 post-review pass). The allow makes the local
/// §4 exception explicit.
#[allow(dead_code)]
pub struct DispatchOnLanding;

/// Marker type that anchors the `orchestration.md ## IntentIndexerChainTrigger`
/// spec H2 against this module. The production entry point is
/// [`emit_intent_indexer_chain_trigger`]; this marker exists so
/// graph-specs equivalence can resolve the H2 to a pub item.
///
/// `#[allow(dead_code)]` — transitional anchor pattern, no production
/// caller intended (council P3a + P5c precedent; see
/// `orchestration.md ## IntentIndexerChainTrigger`).
#[allow(dead_code)]
pub struct IntentIndexerChainTrigger;

/// Marker type that anchors the `orchestration.md ## ChainTriggerEmission`
/// spec H2 against this module. Documents `INTENT_INDEXER_TOPOLOGY` const
/// ownership and the pattern for new chain-trigger emitters; this marker
/// exists so graph-specs equivalence can resolve the H2 to a pub item.
///
/// `#[allow(dead_code)]` — anchor pattern, no production caller intended
/// (council P3a + P5c precedent; see `orchestration.md ## ChainTriggerEmission`).
#[allow(dead_code)]
pub struct ChainTriggerEmission;

/// Topology name used for the synthesized verifier brief that runs
/// against a meta-brief's `success_criteria` when all children ship.
/// Pulled out so a test or seed override can reference it by name.
pub(crate) const DOL_VERIFIER_TOPOLOGY: &str = "agentry-verify-v0";

/// Topology name used for the synthesized intent-indexer brief emitted
/// on every terminal verdict. Production caller: `emit_intent_indexer_chain_trigger`.
pub const INTENT_INDEXER_TOPOLOGY: &str = "agentry-sleeptime-v0";

/// Hook called once per brief when it reaches terminal verdict (success
/// or failure). Wires the brief into the meta-brief's lifecycle if it
/// carries either `payload.verifies_brief_id` (this brief IS a
/// verifier) or `parent_brief = Some(meta_id)` (this brief is a child
/// of a meta-brief).
///
/// `dol` carries the [`DolEmitPort`] + [`DolRecordPort`] write-side
/// surfaces declared in `orchestration.md`; the production adapter is
/// [`crate::lifecycle_redis::RedisDolAdapter`]. `conn` stays for the
/// orthogonal brief-substrate reads + verifier-brief XADD inside
/// [`on_all_children_resolved`].
///
/// `pub` so the daemon binary's terminal-handler callsites can invoke
/// it from outside `daemon.rs`.
pub async fn dol_on_brief_terminal<D>(
    conn: &mut ConnectionManager,
    brief: &Brief,
    kind: &VerdictKind,
    dol: &mut D,
) -> Result<()>
where
    D: DolEmitPort + DolRecordPort,
{
    let verdict = Verdict::new(brief.id.clone(), kind.clone());

    if let Some(meta_id) = brief
        .payload
        .get("verifies_brief_id")
        .and_then(|v| v.as_str())
    {
        dol.record_verifier_verdict(meta_id, &verdict)
            .await
            .map_err(dol_to_infra)?;
        tracing::info!(
            verifier = %brief.id,
            meta = %meta_id,
            kind = ?kind,
            "DOL: verifier verdict recorded; composing meta verdict"
        );
        compose_meta_verdict(conn, meta_id, dol).await?;
        return Ok(());
    }

    if let Some(meta_id) = &brief.parent_brief {
        let pending = match dol
            .record_child_verdict(&meta_id.0, &brief.id, &verdict)
            .await
            .map_err(dol_to_infra)?
        {
            None => {
                tracing::info!(
                    child = %brief.id,
                    meta = %meta_id,
                    kind = ?kind,
                    "DOL: child not in children_pending — not a registered child; recording nothing"
                );
                return Ok(());
            }
            Some(n) => n,
        };
        tracing::info!(
            child = %brief.id,
            meta = %meta_id,
            kind = ?kind,
            pending_remaining = pending,
            "DOL: child verdict recorded"
        );
        if pending == 0 {
            on_all_children_resolved(conn, &meta_id.0, dol).await?;
        }
    }

    Ok(())
}

/// Synthesize and dispatch a verifier brief for `meta_id` when all children
/// shipped. Falls back to composing the meta verdict directly when at least
/// one child failed.
async fn dispatch_verifier_brief<D>(
    conn: &mut ConnectionManager,
    meta_brief: &Brief,
    meta_id: &str,
    criterion: String,
    dol: &mut D,
) -> Result<()>
where
    D: DolEmitPort + DolRecordPort,
{
    if !children_all_shipped(conn, meta_id).await? {
        tracing::info!(
            meta = %meta_id,
            "DOL: at least one child failed — skipping verifier dispatch"
        );
        return compose_meta_verdict(conn, meta_id, dol).await;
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

    let pending_key = BriefId(meta_id.to_string()).key_verifier_pending();
    let _: () = conn.set(&pending_key, verifier_id.as_str()).await?;
    redis_io::submit_brief(conn, &verifier_brief).await?;
    tracing::info!(
        meta = %meta_id,
        verifier = %verifier_id,
        "DOL: verifier brief synthesized and dispatched"
    );
    Ok(())
}

/// Called when the last child of a meta-brief resolves. If the
/// meta-brief declared `success_criteria`, synthesize and dispatch a
/// verifier brief (which will compose the meta verdict once IT
/// resolves). Otherwise compose immediately from the children's
/// verdicts alone.
pub(crate) async fn on_all_children_resolved<D>(
    conn: &mut ConnectionManager,
    meta_id: &str,
    dol: &mut D,
) -> Result<()>
where
    D: DolEmitPort + DolRecordPort,
{
    let meta_brief = redis_io::fetch_brief_body(conn, meta_id).await?;

    let criterion = meta_brief
        .payload
        .get("success_criteria")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(criterion) = criterion {
        dispatch_verifier_brief(conn, &meta_brief, meta_id, criterion, dol).await
    } else {
        tracing::info!(
            meta = %meta_id,
            "DOL: no success_criteria — composing meta verdict from children only"
        );
        compose_meta_verdict(conn, meta_id, dol).await
    }
}

/// Read children + verifier state from Redis, compose the meta-brief's
/// final verdict, atomically claim+emit via [`DolEmitPort`], and clean
/// up the helper keys.
///
/// Idempotency + atomicity are gated by [`DolEmitPort::try_emit_meta_verdict`],
/// which wraps the EVAL-backed SETNX-then-XADD into one Redis round
/// trip and returns an [`EmitGuardOutcome`] so the surface is typed
/// rather than boolean. The pre-#1038 shape ran two distinct round
/// trips with a window where a daemon crash could persist the claim
/// without emitting the verdict; the atomic form closes that window.
///
/// Read-side queries (`lrange` on children_verdicts; `get` on
/// verifier_verdict) stay on the raw `ConnectionManager` — the DOL
/// ports declared in `orchestration.md` cover the write-side only.
///
/// `pub` so the integration test in `tests/daemon_test.rs` can drive
/// the composer directly with a real Redis connection + adapter.
#[tracing::instrument(skip(conn, dol), fields(meta = %meta_id))]
pub async fn compose_meta_verdict<D>(
    conn: &mut ConnectionManager,
    meta_id: &str,
    dol: &mut D,
) -> Result<()>
where
    D: DolEmitPort + DolRecordPort,
{
    tracing::info!("DOL: compose_meta_verdict entered");

    let meta_brief_id = BriefId(meta_id.to_string());
    let verdicts_key = meta_brief_id.key_children_verdicts();
    let verifier_verdict_key = meta_brief_id.key_verifier_verdict();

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

    // Canonical-flag guard: defer to the brief lifecycle's verdict_emitted
    // flag before the DOL-internal SETNX claim. The DOL claim key is not
    // the sole authority — a brief whose lifecycle already emitted a
    // terminal verdict must not receive a second emit from the compose path
    // (brief_lifecycle.md owns the flag; orchestration.md ## DispatchOnLanding
    // "canonical-terminal-flag" paragraph). Two disagreeing emitters gated on
    // two separate keys is the split-brain that produced the double verdict in
    // the brf_work_1787b2 incident.
    let verdict_emitted_key = BriefId(meta_id.to_string()).key_verdict_emitted();
    let already_emitted: bool = conn.exists(&verdict_emitted_key).await?;
    if already_emitted {
        tracing::info!(
            meta = %meta_id,
            "DOL: compose refused — verdict_emitted flag already set (canonical terminal guard)"
        );
        return Ok(());
    }

    match dol
        .try_emit_meta_verdict(meta_id, &final_verdict)
        .await
        .map_err(dol_to_infra)?
    {
        EmitGuardOutcome::AlreadyClaimed => {
            tracing::info!(
                meta = %meta_id,
                "DOL: meta verdict XADD already emitted (idempotency gate); skipping"
            );
            return Ok(());
        }
        EmitGuardOutcome::FirstClaim { verdict_stream_id } => {
            tracing::info!(
                brief = %final_verdict.brief.0,
                kind = ?final_verdict.kind,
                stream_id = %verdict_stream_id,
                "meta verdict emitted"
            );
        }
    }

    dol.cleanup_meta_keys(meta_id).await.map_err(dol_to_infra)?;

    tracing::info!(
        meta = %meta_id,
        kind = ?final_kind,
        children = children.len(),
        verifier = verifier.is_some(),
        "DOL: meta verdict composed"
    );
    Ok(())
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
    let verdicts_key = BriefId(meta_id.to_string()).key_children_verdicts();
    let raw: Vec<String> = conn.lrange(&verdicts_key, 0, -1).await?;
    Ok(raw
        .iter()
        .filter_map(|s| serde_json::from_str::<Verdict>(s).ok())
        .all(|v| matches!(v.kind, VerdictKind::Shipped)))
}

/// Synthesize and submit one intent-indexer brief on terminal verdict.
///
/// Fires once per brief alongside [`dol_on_brief_terminal`] — DOL owns
/// meta-brief lifecycle, this fn owns the memory-substrate trigger.
///
/// Idempotency is gated by a `SET NX EX` on `agentry:iit:{brief_id}:emitted`
/// (24 h TTL). If the key already exists (daemon retry / crash-restart), logs
/// at INFO and returns `Ok(())` — exactly-once semantics without a loop.
///
/// If the source brief has no `target_repo`, logs at INFO and returns
/// `Ok(())` (non-error short-circuit). Failure to submit the synthesized
/// brief returns `Err` so the caller can log at WARN without blocking the
/// terminal verdict path.
///
/// `pub` — called from `crate::daemon::dispatch_brief` (cross-module).
pub async fn emit_intent_indexer_chain_trigger(
    conn: &mut ConnectionManager,
    brief: &Brief,
) -> Result<()> {
    // Self-recursion guard (#1082): indexer briefs themselves terminate and
    // would re-trigger the reducer on their own terminal verdict, producing
    // an infinite cascade (observed live 2026-05-25, depth 4 before manual
    // abort). The guard runs BEFORE the idempotency sentinel so a no-op skip
    // does not consume the source-brief sentinel slot. The exactly-once
    // sentinel is keyed per source brief id, which does NOT prevent recursion
    // across distinct synthesized descendants — each has its own id and its
    // own sentinel. The topology check is the structural fix.
    if brief.topology.name == INTENT_INDEXER_TOPOLOGY {
        tracing::info!(
            brief = %brief.id,
            topology = %brief.topology.name,
            "intent-indexer skip: source brief is itself on the indexer topology (self-recursion guard, #1082)"
        );
        return Ok(());
    }

    let tr = match brief.target_repo() {
        Some(t) => t.to_string(),
        None => {
            tracing::info!(brief = %brief.id, "intent-indexer skip: brief has no target_repo");
            return Ok(());
        }
    };

    // Idempotency gate: exactly-once per source brief across crash-restarts.
    let emit_key = format!("agentry:iit:{}:emitted", brief.id.0);
    let claimed = orchestrator_infra::redis_io::set_nx_ex(conn, &emit_key, "1", 86400).await?;
    if !claimed {
        tracing::info!(
            brief = %brief.id,
            "intent-indexer skip: already emitted (idempotency gate)"
        );
        return Ok(());
    }

    let synth_id = format!("brf_idx_{}_{}", brief.id.0, now().timestamp());
    let mut payload_obj = serde_json::Map::new();
    payload_obj.insert(
        "source_brief_id".into(),
        serde_json::Value::String(brief.id.0.clone()),
    );
    payload_obj.insert("target_repo".into(), serde_json::Value::String(tr.clone()));

    let synth = Brief {
        id: BriefId(synth_id),
        project: None,
        topology: VersionedRef::new(INTENT_INDEXER_TOPOLOGY, 1),
        payload: serde_json::Value::Object(payload_obj),
        kind: None,
        contract: None,
        budget: Budget {
            max_tokens: None,
            max_wall_seconds: Some(120),
            max_usd: None,
        },
        escalation: brief.escalation,
        parent_brief: None,
        cohort_labels: vec![],
        redeploy_required: vec![],
        submitted_by: "daemon-intent-indexer".into(),
        submitted_at: now(),
    };

    redis_io::submit_brief(conn, &synth).await?;
    tracing::info!(
        source = %brief.id,
        indexer = %synth.id,
        target_repo = %tr,
        "intent-indexer chain trigger submitted"
    );
    Ok(())
}
