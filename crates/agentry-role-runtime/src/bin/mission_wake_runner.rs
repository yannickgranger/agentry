//! mission-wake-runner — ORIENT/SELECT/FRAME/DISPATCH for the Captain mission
//! loop (#475 B3b2).
//!
//! Reads `MissionIntent` from `.agentry/mission.toml` at the workspace root,
//! gathers offensive candidates via the forge API, reads in-flight brief IDs
//! from Redis, calls the pure `orient()` + `select()` fold (ORIENT/SELECT),
//! spawns a Captain Claude session that authors the mission-advance brief's
//! Contract (FRAME), and submits the brief to Redis (DISPATCH). Emits the
//! result as a single JSON document on stdout. Exits 0 on success including
//! the no-mission and no-candidate cases.
//!
//! Per INV-mission-contract (`specs/concepts/mission.md`): a wake that cannot
//! produce a non-empty anchored Contract records a loop no-op and dispatches
//! nothing. Per INV-mission-provenance: the dispatched brief carries the
//! selected objective's `issue_number` as the provenance join key.
//!
//! ## Environment variables
//!
//! - `MISSION_WORKSPACE_ROOT` — target-repo workspace path (default: `/workspace`)
//! - `MISSION_FORGE_BASE_URL` — forge base URL, e.g. `https://gitea.example.com`
//!   (required when a mission is present)
//! - `GITEA_TOKEN` — forge authentication token (required when a mission is present)
//! - `AGENTRY_REDIS__URL` — Redis URL for in-flight brief lookup and brief submission
//!   (required when a mission is present)
//! - `MISSION_WAKE_BRIEF_ID` — wake brief ID used for FRAME transcript naming
//!   (default: `"mission-wake"`)
//! - `AGENTRY_TRANSCRIPTS_DIR` — transcript directory for the FRAME session
//!   (default: `/transcripts`)

use agentry_role_runtime::mission_frame_dispatch::{
    build_frame_prompt, compose_mission_advance_brief, frame_transcripts_dir, ground_cfdb_qnames,
    parse_contract_from_text, run_frame_session, QnameGroundingOutcome,
};
use agentry_role_runtime::mission_gatherer::{
    assemble_from_snapshot, fetch_single_issue_body, gather_offensive_candidates,
    load_mission_intent, read_in_flight_brief_ids, resolve_active_issue_numbers,
};
use agentry_role_runtime::trace::{emit_done, emit_event, DoneGuard};
use orchestrator_infra::{redis_io, Config};
use orchestrator_types::{BriefId, EventVerdict, MissionIntent, OffensiveCandidate};
use redis::aio::ConnectionManager;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process;

#[tokio::main]
async fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        process::exit(0);
    }
    let _guard = DoneGuard::new();

    let workspace_root = PathBuf::from(
        std::env::var("MISSION_WORKSPACE_ROOT").unwrap_or_else(|_| "/workspace".to_string()),
    );

    let intent = match load_mission_intent(&workspace_root) {
        Ok(Some(i)) => i,
        Ok(None) => {
            emit_event(json!({"no_mission": true}));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
        Err(e) => {
            emit_event(json!({
                "error": "load_mission_intent failed",
                "detail": e.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let forge_base_url = match std::env::var("MISSION_FORGE_BASE_URL") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            emit_event(json!({
                "error": "MISSION_FORGE_BASE_URL is required when a mission is present",
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let token = match std::env::var("GITEA_TOKEN") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            emit_event(json!({
                "error": "GITEA_TOKEN is required when a mission is present",
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let cfg = match Config::load() {
        Ok(c) => c,
        Err(e) => {
            emit_event(json!({
                "error": "Config::load failed",
                "detail": e.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let mut conn = match redis_io::connect(&cfg.redis).await {
        Ok(c) => c,
        Err(e) => {
            emit_event(json!({
                "error": "redis_io::connect failed",
                "detail": e.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let (candidates, truncated) = gather_offensive_candidates(&intent, &forge_base_url, &token);

    let repo_slug = intent.target_repo.slug();
    let in_flight_ids = match read_in_flight_brief_ids(&mut conn, &repo_slug).await {
        Ok(ids) => ids,
        Err(e) => {
            emit_event(json!({
                "error": "read_in_flight_brief_ids failed",
                "detail": e.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let active_issue_numbers = resolve_active_issue_numbers(&mut conn, &in_flight_ids).await;

    let (chosen, state) =
        assemble_from_snapshot(&intent, candidates, in_flight_ids, active_issue_numbers);

    let session_id =
        std::env::var("MISSION_WAKE_BRIEF_ID").unwrap_or_else(|_| "mission-wake".to_string());
    let transcripts_dir = frame_transcripts_dir();

    let (chosen_json, dispatch_outcome) = match chosen {
        Some((candidate, rationale)) => {
            let owner = intent.target_repo.owner().to_owned();
            let repo = intent.target_repo.repo().to_owned();
            let outcome = match fetch_single_issue_body(
                &forge_base_url,
                &owner,
                &repo,
                candidate.issue_ref,
                &token,
            ) {
                Ok(body) => {
                    do_frame_and_dispatch(
                        &intent,
                        &candidate,
                        &rationale,
                        &body,
                        &mut conn,
                        FrameSessionEnv {
                            session_id: &session_id,
                            transcripts_dir: &transcripts_dir,
                            workspace_root: &workspace_root,
                        },
                    )
                    .await
                }
                Err(e) => json!({
                    "loop_no_op": true,
                    "reason": format!("fetch_single_issue_body failed: {e}"),
                }),
            };
            let chosen_val = json!({"candidate": candidate, "rationale": rationale});
            (chosen_val, outcome)
        }
        None => (
            Value::Null,
            json!({"loop_no_op": true, "reason": "no candidate selected"}),
        ),
    };

    let out = json!({
        "no_mission": false,
        "chosen": chosen_json,
        "dispatch_outcome": dispatch_outcome,
        "objective_states": state.objective_states,
        "in_flight": state.in_flight,
        "progress": state.progress,
        "truncated": truncated,
    });
    emit_event(out);
    emit_done(EventVerdict::Shipped, None);
}

/// Environment-derived inputs for one FRAME session: the session id labelling
/// the transcript, the directory transcripts land in, and the workspace the
/// qname-grounding cfdb snapshot is extracted from.
struct FrameSessionEnv<'a> {
    session_id: &'a str,
    transcripts_dir: &'a str,
    workspace_root: &'a Path,
}

/// FRAME then DISPATCH for the chosen candidate.
///
/// The blocking FRAME session (`run_frame_session`) is isolated from the async
/// executor via `tokio::task::spawn_blocking` — the subprocess and file I/O
/// may occupy the current thread for up to the full `CLAUDE_P_TIMEOUT` and
/// must not stall the tokio runtime.
///
/// After parsing the Contract, runs `ground_cfdb_qnames` (INV-mission-qname-grounding)
/// to canonicalize or downgrade every Cfdb anchor before submit. Emits a
/// structured trace event for each canonicalized or downgraded assertion so a
/// stalled objective's grounding history is readable from the stream.
///
/// Per INV-mission-contract: if FRAME cannot produce a non-empty anchored
/// Contract, the outcome is `loop_no_op` and nothing is submitted to Redis.
async fn do_frame_and_dispatch(
    intent: &MissionIntent,
    candidate: &OffensiveCandidate,
    select_rationale: &str,
    issue_body: &str,
    conn: &mut ConnectionManager,
    env: FrameSessionEnv<'_>,
) -> Value {
    let prompt = build_frame_prompt(intent, candidate, select_rationale, issue_body);

    // Clone owned strings for the spawn_blocking closure (Send + 'static).
    let sid = env.session_id.to_owned();
    let tdir = env.transcripts_dir.to_owned();
    let frame_result =
        tokio::task::spawn_blocking(move || run_frame_session(&sid, &prompt, &tdir)).await;

    let frame_text = match frame_result {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => {
            return json!({
                "loop_no_op": true,
                "reason": format!("run_frame_session failed: {e}"),
            })
        }
        Err(e) => {
            return json!({
                "loop_no_op": true,
                "reason": format!("frame session thread panicked: {e}"),
            })
        }
    };

    let advance_brief_id = BriefId::fresh();
    let parsed_contract = match parse_contract_from_text(&frame_text, &advance_brief_id) {
        Some(c) => c,
        None => {
            return json!({
                "loop_no_op": true,
                "reason": "FRAME session did not produce a valid non-empty anchored Contract",
            })
        }
    };

    // Ground every Cfdb anchor qname against the workspace cfdb snapshot before
    // submit — INV-mission-qname-grounding. Canonicalize suffix matches; downgrade
    // unresolvable qnames to Behavior anchors. The grounding is blocking but fast
    // (one extract + one list query, both synchronous).
    let (contract, grounding_events) = ground_cfdb_qnames(parsed_contract, env.workspace_root);

    // Emit structured trace events for canonicalized and downgraded outcomes so
    // the grounding history of a stalled objective is readable from the stream.
    for (id, outcome) in &grounding_events {
        match outcome {
            QnameGroundingOutcome::ExactMatch => {}
            QnameGroundingOutcome::UniqueSuffixMatch {
                original_qname,
                canonical_qname,
            } => {
                emit_event(json!({
                    "grounding": "canonicalized",
                    "assertion_id": id.0,
                    "original_qname": original_qname,
                    "canonical_qname": canonical_qname,
                }));
            }
            QnameGroundingOutcome::AmbiguousOrMissing {
                original_qname,
                reason,
            } => {
                emit_event(json!({
                    "grounding": "downgraded",
                    "assertion_id": id.0,
                    "original_qname": original_qname,
                    "reason": reason,
                }));
            }
        }
    }

    let brief = compose_mission_advance_brief(candidate.issue_ref, contract, intent);
    let brief_id_str = brief.id.0.clone();
    match redis_io::submit_brief(conn, &brief).await {
        Ok(_) => json!({
            "dispatched": true,
            "brief_id": brief_id_str,
            "issue_number": candidate.issue_ref,
        }),
        Err(e) => json!({
            "loop_no_op": true,
            "reason": format!("submit_brief failed: {e}"),
        }),
    }
}
