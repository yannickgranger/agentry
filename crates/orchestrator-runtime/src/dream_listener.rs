//! Dream listener — the anti-corruption relay on `agentry:verdicts`. It
//! tails the verdict stream with a persisted cursor at
//! `agentry:cursor:dreaming-listener`; on each terminal `Failed` verdict
//! that is not itself a dream brief and is not an operator-authoring
//! rejection, it emits a `brief_failed` `Trigger` event onto
//! `agentry:dreaming:triggers`. The `meta_captain_dispatcher` consumes
//! that trigger and composes the meta-brief — the listener composes
//! nothing.
//!
//! The cursor + block-window pattern mirrors
//! `lifecycle_redis::RedisEventSource::next` — 2s block, count 16,
//! "0-0" first-start.

use ed25519_dalek::SigningKey;
use orchestrator_infra::redis_io::{self, redis_value_as_str, StreamEntry, StreamRead};
use orchestrator_infra::Result;
use orchestrator_types::dreaming::SELF_DREAM_TOPOLOGY;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::{BriefId, Trigger, Verdict, VerdictKind};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

const CURSOR_KEY: &str = "agentry:cursor:dreaming-listener";
const VERDICTS_STREAM: &str = "agentry:verdicts";
const TRIGGERS_STREAM: &str = "agentry:dreaming:triggers";
const STREAM_MAXLEN: i64 = 1000;
const DREAM_BRIEF_PREFIX: &str = "brf_dream_";
const XREAD_BLOCK_MS: usize = 2_000;
const XREAD_COUNT: usize = 16;
const BACKOFF_BASE_SECS: u64 = 1;
const BACKOFF_CAP_SECS: u64 = 30;

/// Subscribe to `agentry:verdicts`, filter for `VerdictKind::Failed`,
/// and emit a `brief_failed` `Trigger` event onto
/// `agentry:dreaming:triggers` so the `meta_captain_dispatcher` composes
/// and dispatches the post-mortem dream brief. The loop is infinite and
/// self-healing: any Redis or deserialization error is logged at WARN and
/// the loop continues after a bounded exponential backoff.
///
/// `signing_key` is reserved for future permit-signing (#601 council
/// promotion gate); this slice does not yet sign.
pub async fn run_dream_listener(
    mut conn: ConnectionManager,
    signing_key: SigningKey,
) -> Result<()> {
    let _ = &signing_key;
    let mut backoff_exp: u32 = 0;

    loop {
        let cursor = match conn.get::<_, Option<String>>(CURSOR_KEY).await {
            Ok(Some(c)) => c,
            Ok(None) => "0-0".to_string(),
            Err(e) => {
                tracing::warn!(error = %e, "dream_listener: GET cursor failed");
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };

        let groups = match redis_io::xread_block(
            &mut conn,
            &[VERDICTS_STREAM],
            &[cursor.as_str()],
            XREAD_BLOCK_MS,
            XREAD_COUNT,
        )
        .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "dream_listener: XREAD failed");
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };

        backoff_exp = 0;

        let Some(groups) = groups else { continue };

        drain_verdict_batch(&mut conn, groups, &mut backoff_exp).await;
    }
}

/// Drain all entries in `groups` (a batch from one `XREAD` reply), processing
/// each through [`process_verdict_entry`]. Backoff state is shared across the
/// batch so a retriable failure on one entry propagates the sleep to the next.
async fn drain_verdict_batch(
    conn: &mut ConnectionManager,
    groups: Vec<StreamRead>,
    backoff_exp: &mut u32,
) {
    for group in groups {
        for entry in group.entries {
            process_verdict_entry(conn, entry, backoff_exp).await;
        }
    }
}

/// Deserialize and dispatch a single verdict stream entry. Advances the cursor
/// on every conclusive outcome (dispatched, skipped, unrecoverable error); on a
/// retriable Redis error the cursor is left untouched and backoff is applied so
/// the outer loop re-reads the entry.
async fn process_verdict_entry(
    conn: &mut ConnectionManager,
    entry: StreamEntry,
    backoff_exp: &mut u32,
) {
    let stream_id = entry.id.clone();
    let Some(verdict_body) = entry.fields.get("verdict").and_then(redis_value_as_str) else {
        tracing::warn!(stream_id = %stream_id, "dream_listener: entry missing 'verdict' field");
        persist_cursor(conn, &stream_id).await;
        return;
    };
    let verdict: Verdict = match serde_json::from_str(&verdict_body) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, stream_id = %stream_id, "dream_listener: verdict deserialize failed");
            persist_cursor(conn, &stream_id).await;
            return;
        }
    };
    let done = handle_verdict(conn, &verdict, &stream_id).await;
    if !done {
        apply_backoff(backoff_exp).await;
    }
}

/// Process a single deserialized verdict. Encapsulates the storm-guard
/// fences (dream-prefix short-circuit, missing-body refusal, self-
/// topology suppression) so peer tests can drive them without spawning
/// the full listener daemon. The cursor is advanced inside this function
/// whenever the verdict is conclusively handled; on retriable Redis
/// errors the cursor is left untouched and `false` is returned so the
/// caller can apply backoff and re-read the same entry.
///
/// Returns `true` when the verdict has been handled (dispatched,
/// skipped, or guarded); `false` when a retriable Redis error occurred
/// and the caller should back off before reading the next batch.
///
/// `#[doc(hidden)]` because this is an internal listener invariant, not
/// a public daemon surface; it is exposed only so peer integration tests
/// can drive the storm-guard fences without spawning the full daemon.
/// Inline `#[cfg(test)] mod tests` in `src/` is banned by
/// `arch-ban-inline-cfg-test-in-src`, hence the `pub` hatch.
#[doc(hidden)]
pub async fn handle_verdict(
    conn: &mut ConnectionManager,
    verdict: &Verdict,
    stream_id: &str,
) -> bool {
    if !matches!(verdict.kind, VerdictKind::Failed) {
        persist_cursor(conn, stream_id).await;
        return true;
    }

    let failed_brief_id = verdict.brief.0.clone();

    // Fence 1: brief-id prefix is the constant-time invariant of the
    // dream topology — every dream meta-brief id is minted as
    // `brf_dream_<uuidv7>` in `meta_captain_dispatcher::synthesize_meta_brief`.
    // Short-circuit
    // before the body fetch so a missing/orphaned `:body` key on a dream
    // brief cannot leak through to the dispatch path.
    if failed_brief_id.starts_with(DREAM_BRIEF_PREFIX) {
        tracing::info!(
            brief = %failed_brief_id,
            "dream_listener: self-trigger guard hit (failed brief id has dream prefix); skipping"
        );
        persist_cursor(conn, stream_id).await;
        return true;
    }

    match check_reason_gate(conn, &failed_brief_id).await {
        ReasonGate::Skip => {
            persist_cursor(conn, stream_id).await;
            return true;
        }
        ReasonGate::Retry => return false,
        ReasonGate::Proceed => {}
    }

    let target_repo = match resolve_target_repo(conn, &failed_brief_id).await {
        BodyOutcome::Skip => {
            persist_cursor(conn, stream_id).await;
            return true;
        }
        BodyOutcome::Retry => return false,
        BodyOutcome::Proceed(tr) => tr,
    };

    match emit_brief_failed_trigger(conn, &failed_brief_id, target_repo).await {
        EmitBriefFailedOutcome::Emitted => {}
        EmitBriefFailedOutcome::NotEmitted => {
            persist_cursor(conn, stream_id).await;
            return true;
        }
        EmitBriefFailedOutcome::Retry => return false,
    }

    persist_cursor(conn, stream_id).await;
    true
}

/// Outcome of the reason-gate check (a terminal Failed verdict whose brief
/// `:state` records an operator-authoring rejection should not trigger a
/// dream brief). `Skip` = swallow and advance cursor; `Retry` = retriable
/// Redis error, caller should back off; `Proceed` = forward to dispatch.
enum ReasonGate {
    Skip,
    Retry,
    Proceed,
}

/// Read `agentry:brief:<id>:state` and decide whether this failure should
/// be skipped because it was caused by intake/preflight (operator-authoring
/// fault) rather than execution. Fail-open: a missing or unparseable
/// `:state` falls through to `Proceed` so a genuine execution failure is
/// never silently dropped.
async fn check_reason_gate(conn: &mut ConnectionManager, failed_brief_id: &str) -> ReasonGate {
    let state_key = BriefId(failed_brief_id.to_string()).key_state();
    let state_raw: Option<String> = match conn.get(&state_key).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, brief = %failed_brief_id, "dream_listener: GET brief state failed");
            return ReasonGate::Retry;
        }
    };
    let Some(raw) = state_raw else {
        tracing::debug!(brief = %failed_brief_id, "dream_listener: brief state absent; falling through to dispatch (fail-open)");
        return ReasonGate::Proceed;
    };
    match serde_json::from_str::<BriefStateRecord>(&raw) {
        Ok(record) if is_operator_authoring_terminal(&record.state) => {
            tracing::info!(
                brief = %failed_brief_id,
                "dream_listener: skipping intake-reject/preflight terminal; not an execution failure"
            );
            ReasonGate::Skip
        }
        Ok(_) => ReasonGate::Proceed,
        Err(e) => {
            tracing::debug!(error = %e, brief = %failed_brief_id, "dream_listener: brief state unparseable; falling through to dispatch (fail-open)");
            ReasonGate::Proceed
        }
    }
}

/// True when `state` is a `Failed` terminal whose `Reason` is one of the
/// operator-authoring rejection discriminants (`IntakeRejected` /
/// `PreflightSmell`). Matches on enum discriminant only — never on string
/// form of `verdict.reason`.
fn is_operator_authoring_terminal(state: &BriefState) -> bool {
    matches!(
        state,
        BriefState::Failed {
            reason: Reason::IntakeRejected { .. } | Reason::PreflightSmell
        }
    )
}

/// Outcome of the body-fetch + self-topology guard + target_repo extract.
/// `Skip` = swallow and advance cursor (missing body OR self-dream brief);
/// `Retry` = retriable Redis error; `Proceed(target_repo)` = forward to
/// dispatch with the extracted (optional) target_repo value.
enum BodyOutcome {
    Skip,
    Retry,
    Proceed(Option<serde_json::Value>),
}

/// Read `agentry:brief:<id>:body`, apply Fence 2 (missing body refusal)
/// and the self-topology guard, then extract `payload.target_repo` for
/// the trigger envelope.
async fn resolve_target_repo(conn: &mut ConnectionManager, failed_brief_id: &str) -> BodyOutcome {
    let body_key = BriefId(failed_brief_id.to_string()).key_body();
    let body: Option<String> = match conn.get(&body_key).await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(error = %e, brief = %failed_brief_id, "dream_listener: GET brief body failed");
            return BodyOutcome::Retry;
        }
    };
    // Fence 2: structurally-missing body. Intake fast-fail paths can
    // produce a Failed verdict before `:body` is persisted. Without
    // this guard the listener would fall through to dispatch and
    // infinite-loop on any orphaned Failed verdict.
    let Some(body_str) = body else {
        tracing::warn!(
            brief = %failed_brief_id,
            "dream_listener: failed brief body missing; refusing to dispatch (defensive guard)"
        );
        return BodyOutcome::Skip;
    };
    let v: serde_json::Value = match serde_json::from_str(&body_str) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, brief = %failed_brief_id, "dream_listener: brief body parse failed; proceeding without target_repo");
            return BodyOutcome::Proceed(None);
        }
    };
    let topo_name = v
        .get("topology")
        .and_then(|t| t.get("name"))
        .and_then(|n| n.as_str());
    if topo_name == Some(SELF_DREAM_TOPOLOGY) {
        tracing::info!(
            brief = %failed_brief_id,
            "dream_listener: self-trigger guard hit (failed brief is itself a dream brief); skipping"
        );
        return BodyOutcome::Skip;
    }
    BodyOutcome::Proceed(v.get("payload").and_then(|p| p.get("target_repo")).cloned())
}

/// Outcome of a single `emit_brief_failed_trigger` call. Distinct from
/// the outer `handle_verdict` cursor-advance `bool` so serialization
/// failures are not mis-reported as success.
enum EmitBriefFailedOutcome {
    /// Trigger written to the dreaming stream.
    Emitted,
    /// Trigger NOT emitted (non-retriable failure). Caller advances the
    /// cursor so the entry is not re-processed.
    NotEmitted,
    /// Retriable XADD failure. Caller backs off and re-reads the entry.
    Retry,
}

/// Pure relay: emit a `brief_failed` Trigger envelope onto the dreaming
/// triggers stream. `meta_captain_dispatcher` reads `failed_brief_id` +
/// `target_repo` off the envelope and composes the meta-brief. The
/// envelope shape mirrors `fleet_idle_tracker` / `routine_tick_scheduler`:
/// the stream-entry field key is "trigger" and its value is a JSON
/// envelope whose inner `trigger` field is the snake_case variant name.
///
/// On any serialization failure the outcome is `NotEmitted` with a
/// structured WARN — trigger emission is best-effort; a failed emission
/// must report failure, never report success, and never abort the listener.
async fn emit_brief_failed_trigger(
    conn: &mut ConnectionManager,
    failed_brief_id: &str,
    target_repo: Option<serde_json::Value>,
) -> EmitBriefFailedOutcome {
    let trigger_value = match serde_json::to_value(Trigger::BriefFailed) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(
                error = %e,
                brief = %failed_brief_id,
                "dream_listener: BriefFailed serialize failed; trigger not emitted",
            );
            return EmitBriefFailedOutcome::NotEmitted;
        }
    };
    let mut envelope = serde_json::json!({
        "trigger": trigger_value,
        "failed_brief_id": failed_brief_id,
        "at": chrono::Utc::now().to_rfc3339(),
    });
    if let Some(tr) = target_repo {
        envelope["target_repo"] = tr;
    }
    let envelope_json = match serde_json::to_string(&envelope) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(
                error = %e,
                brief = %failed_brief_id,
                "dream_listener: trigger envelope serialize failed; trigger not emitted",
            );
            return EmitBriefFailedOutcome::NotEmitted;
        }
    };

    let xadd = redis_io::xadd_capped(
        conn,
        TRIGGERS_STREAM,
        STREAM_MAXLEN,
        &[("trigger", envelope_json.as_str())],
    )
    .await;
    match xadd {
        Ok(new_id) => {
            tracing::info!(
                failed_brief_id = %failed_brief_id,
                stream_id = %new_id,
                "dream_listener: emitted brief_failed trigger"
            );
            EmitBriefFailedOutcome::Emitted
        }
        Err(e) => {
            tracing::warn!(error = %e, "dream_listener: XADD brief_failed trigger failed");
            EmitBriefFailedOutcome::Retry
        }
    }
}

async fn persist_cursor(conn: &mut ConnectionManager, stream_id: &str) {
    if let Err(e) = conn.set::<_, _, ()>(CURSOR_KEY, stream_id).await {
        tracing::warn!(error = %e, stream_id = %stream_id, "dream_listener: persist cursor failed");
    }
}

async fn apply_backoff(backoff_exp: &mut u32) {
    let secs = BACKOFF_BASE_SECS
        .saturating_mul(1u64 << (*backoff_exp).min(8))
        .min(BACKOFF_CAP_SECS);
    tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
    *backoff_exp = backoff_exp.saturating_add(1);
}
