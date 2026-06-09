//! mission-wake-runner — dry-run ORIENT/SELECT probe for the Captain mission
//! loop (#475 B3b1).
//!
//! Reads `MissionIntent` from `.agentry/mission.toml` at the workspace root,
//! gathers offensive candidates via the forge API, reads in-flight brief IDs
//! from Redis, calls the pure `orient()` + `select()` fold, and emits the
//! result as a single JSON document on stdout. Exits 0 on success including
//! the no-mission case (absent artifact → typed `{"no_mission":true}`, exit 0).
//! Dispatches nothing — it is the loop's deterministic read probe. The
//! FRAME/DISPATCH halves are the follow-up B3b2/B3c slices of #1728.
//!
//! Per `specs/concepts/mission.md` and `specs/drafts/mission.md ## The loop`.
//!
//! ## Environment variables
//!
//! - `MISSION_WORKSPACE_ROOT` — target-repo workspace path (default: `/workspace`)
//! - `MISSION_FORGE_BASE_URL` — forge base URL, e.g. `https://gitea.example.com`
//!   (required when a mission is present)
//! - `GITEA_TOKEN` — forge authentication token (required when a mission is
//!   present)
//! - `AGENTRY_REDIS__URL` — Redis URL for in-flight brief lookup (required
//!   when a mission is present)

use agentry_role_runtime::mission_gatherer::{
    assemble_from_snapshot, gather_offensive_candidates, load_mission_intent,
    read_in_flight_brief_ids, resolve_active_issue_numbers,
};
use orchestrator_infra::{redis_io, Config};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process;

#[tokio::main]
async fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        process::exit(0);
    }

    let workspace_root = PathBuf::from(
        std::env::var("MISSION_WORKSPACE_ROOT").unwrap_or_else(|_| "/workspace".to_string()),
    );

    let intent = match load_mission_intent(&workspace_root) {
        Ok(Some(i)) => i,
        Ok(None) => {
            let out = json!({"no_mission": true});
            let json_str = serde_json::to_string(&out)
                .expect("no-mission JSON must always serialize");
            println!("{json_str}");
            return;
        }
        Err(e) => {
            eprintln!("mission-wake-runner: load_mission_intent failed: {e}");
            process::exit(1);
        }
    };

    let forge_base_url = match std::env::var("MISSION_FORGE_BASE_URL") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            eprintln!(
                "mission-wake-runner: MISSION_FORGE_BASE_URL is required when a mission is present"
            );
            process::exit(1);
        }
    };

    let token = match std::env::var("GITEA_TOKEN") {
        Ok(v) if !v.is_empty() => v,
        _ => {
            eprintln!("mission-wake-runner: GITEA_TOKEN is required when a mission is present");
            process::exit(1);
        }
    };

    let cfg = match Config::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("mission-wake-runner: Config::load failed: {e}");
            process::exit(1);
        }
    };

    let mut conn = match redis_io::connect(&cfg.redis).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("mission-wake-runner: redis_io::connect failed: {e}");
            process::exit(1);
        }
    };

    let (candidates, truncated) = gather_offensive_candidates(&intent, &forge_base_url, &token);

    let repo_slug = intent.target_repo.slug();
    let in_flight_ids = match read_in_flight_brief_ids(&mut conn, &repo_slug).await {
        Ok(ids) => ids,
        Err(e) => {
            eprintln!("mission-wake-runner: read_in_flight_brief_ids failed: {e}");
            process::exit(1);
        }
    };

    let active_issue_numbers =
        resolve_active_issue_numbers(&mut conn, &in_flight_ids).await;

    let (chosen, state) = assemble_from_snapshot(
        &intent,
        candidates,
        in_flight_ids,
        active_issue_numbers,
    );

    let chosen_json: Value = match chosen {
        Some((candidate, rationale)) => json!({
            "candidate": candidate,
            "rationale": rationale,
        }),
        None => Value::Null,
    };

    let out = json!({
        "no_mission": false,
        "chosen": chosen_json,
        "objective_states": state.objective_states,
        "in_flight": state.in_flight,
        "progress": state.progress,
        "truncated": truncated,
    });
    let json_str = serde_json::to_string(&out)
        .expect("wake output is a plain serde_json::Value and must always serialize");
    println!("{json_str}");
}
