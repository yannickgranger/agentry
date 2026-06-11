//! Peer tests for `captain_tick_scheduler` — covers the boot-decision seam,
//! per-engagement envelope construction, the malformed-cron error contract,
//! and seed-validation for the `agentry-captain-mission-v0` topology and
//! `mission-wake-agentry-v1` role.

use orchestrator_infra::MissionEngagement;
use orchestrator_runtime::captain_tick_scheduler::{
    build_captain_tick_payload, parse_captain_tick_cron_spec, scheduler_boot_decision,
};
use orchestrator_types::{AgentRole, RoleName, TeamTopology};
use std::path::PathBuf;

fn seed_topologies_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR")
        .join("seed/topologies")
}

fn seed_roles_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR")
        .join("seed/roles")
}

// ── Boot-decision seam ────────────────────────────────────────────────────────

/// `enabled = false` must not spawn the scheduler regardless of engagements.
#[test]
fn disabled_config_boot_decision_is_skip() {
    let engagement = MissionEngagement {
        captain_instance: "captain-1".into(),
        target_repo: "yg/agentry".into(),
    };
    assert!(
        !scheduler_boot_decision(false, &[engagement]),
        "disabled=false must not spawn the scheduler even with engagements"
    );
}

/// `enabled = true` with empty engagements must not spawn the scheduler.
#[test]
fn enabled_but_no_engagements_boot_decision_is_skip() {
    assert!(
        !scheduler_boot_decision(true, &[]),
        "enabled=true with no engagements must not spawn the scheduler"
    );
}

/// `enabled = true` with at least one engagement must spawn the scheduler.
#[test]
fn enabled_with_engagement_boot_decision_is_run() {
    let engagement = MissionEngagement {
        captain_instance: "captain-1".into(),
        target_repo: "yg/agentry".into(),
    };
    assert!(
        scheduler_boot_decision(true, &[engagement]),
        "enabled=true with an engagement must spawn the scheduler"
    );
}

// ── Per-engagement fan-out ────────────────────────────────────────────────────

/// Each engagement in a tick produces one envelope carrying its own
/// `captain_instance` and `target_repo`. Correct trigger variant is emitted.
#[test]
fn per_engagement_fan_out_yields_one_envelope_per_engagement() {
    let engagements = [
        MissionEngagement {
            captain_instance: "cap-1".into(),
            target_repo: "yg/agentry".into(),
        },
        MissionEngagement {
            captain_instance: "cap-2".into(),
            target_repo: "yg/glean".into(),
        },
    ];
    let at = "2026-06-11T06:00:00Z";

    let payloads: Vec<_> = engagements
        .iter()
        .map(|e| build_captain_tick_payload(at, e).expect("CaptainTick serializes"))
        .collect();

    assert_eq!(
        payloads.len(),
        2,
        "must produce exactly one envelope per engagement"
    );

    // Both envelopes carry the correct trigger variant.
    for payload in &payloads {
        assert_eq!(
            payload.get("trigger").and_then(|v| v.as_str()),
            Some("captain_tick"),
            "envelope must carry the captain_tick trigger variant"
        );
        assert_eq!(
            payload.get("at").and_then(|v| v.as_str()),
            Some(at),
            "envelope must carry the tick timestamp"
        );
    }

    // Each envelope carries its engagement's identity.
    assert_eq!(
        payloads[0].get("captain_instance").and_then(|v| v.as_str()),
        Some("cap-1"),
        "first envelope must carry cap-1's captain_instance"
    );
    assert_eq!(
        payloads[0].get("target_repo").and_then(|v| v.as_str()),
        Some("yg/agentry"),
        "first envelope must carry yg/agentry target_repo"
    );
    assert_eq!(
        payloads[1].get("captain_instance").and_then(|v| v.as_str()),
        Some("cap-2"),
        "second envelope must carry cap-2's captain_instance"
    );
    assert_eq!(
        payloads[1].get("target_repo").and_then(|v| v.as_str()),
        Some("yg/glean"),
        "second envelope must carry yg/glean target_repo"
    );
}

// ── Malformed-cron error names the variable ───────────────────────────────────

/// A malformed cron spec must return an error whose message names
/// `AGENTRY_MISSION__ROUTINE_CRON` so the operator can identify the
/// misconfigured variable in the daemon log.
#[test]
fn malformed_cron_error_names_the_config_variable() {
    let err = parse_captain_tick_cron_spec("not a valid cron")
        .expect_err("must return Err for malformed cron spec");
    assert!(
        err.to_string().contains("AGENTRY_MISSION__ROUTINE_CRON"),
        "error message must name AGENTRY_MISSION__ROUTINE_CRON, got: {err}"
    );
}

/// An empty cron spec must also return an error naming the variable.
#[test]
fn empty_cron_spec_error_names_the_config_variable() {
    let err = parse_captain_tick_cron_spec("").expect_err("must return Err for empty cron spec");
    assert!(
        err.to_string().contains("AGENTRY_MISSION__ROUTINE_CRON"),
        "error message must name AGENTRY_MISSION__ROUTINE_CRON for empty spec, got: {err}"
    );
}

/// A valid cron spec must parse without error.
#[test]
fn valid_cron_spec_parses_successfully() {
    parse_captain_tick_cron_spec("0 6 * * *")
        .expect("daily 06:00 UTC cron spec must parse successfully");
}

// ── Seed-validation: topology and role JSONs ──────────────────────────────────

/// `agentry-captain-mission-v0.json` must parse to a `TeamTopology` with the
/// correct name, version, single role (mission-wake-agentry), empty message
/// graph, and zero retries.
#[test]
fn agentry_captain_mission_v0_topology_seed_parses_correctly() {
    let path = seed_topologies_dir().join("agentry-captain-mission-v0.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let parsed: TeamTopology =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));

    assert_eq!(
        parsed.name.0, "agentry-captain-mission-v0",
        "topology name must be agentry-captain-mission-v0"
    );
    assert_eq!(parsed.version, 1, "topology version must be 1");
    assert_eq!(
        parsed.roles.len(),
        1,
        "captain-mission topology must have exactly one role"
    );
    assert_eq!(
        parsed.roles[0].name.0, "mission-wake-agentry",
        "topology role must be mission-wake-agentry"
    );
    assert_eq!(
        parsed.roles[0].version, 1,
        "mission-wake-agentry role version must be 1"
    );
    assert_eq!(
        parsed.terminal_role.name.0, "mission-wake-agentry",
        "terminal_role must be mission-wake-agentry"
    );
    assert!(
        parsed.message_graph.is_empty(),
        "single-role topology must have an empty message_graph"
    );
    assert_eq!(
        parsed.max_retries, 0,
        "captain-mission topology max_retries must be 0"
    );
}

/// `mission-wake-agentry-v1.json` must parse to an `AgentRole` with the
/// correct name, version, claude-max model, workspace_mount present, and
/// `AGENTRY_REDIS__URL` in passthru_env.
#[test]
fn mission_wake_agentry_v1_role_seed_parses_correctly() {
    let path = seed_roles_dir().join("mission-wake-agentry-v1.json");
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let parsed: AgentRole =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));

    assert_eq!(
        parsed.name,
        RoleName("mission-wake-agentry".into()),
        "role name must be mission-wake-agentry"
    );
    assert_eq!(parsed.version, 1, "role version must be 1");
    assert_eq!(
        parsed.model.as_deref(),
        Some("claude-max"),
        "mission-wake role must use claude-max for the FRAME session"
    );
    assert!(
        parsed.workspace_mount.is_some(),
        "mission-wake role must declare a workspace_mount (runner reads .agentry/mission.toml)"
    );
    assert!(
        parsed
            .passthru_env
            .iter()
            .any(|v| v == "AGENTRY_REDIS__URL"),
        "mission-wake role must passthru AGENTRY_REDIS__URL for Redis access"
    );
    assert!(
        parsed.passthru_env.iter().any(|v| v == "GITEA_TOKEN"),
        "mission-wake role must passthru GITEA_TOKEN for forge API access"
    );
    assert!(
        parsed
            .passthru_env
            .iter()
            .any(|v| v == "MISSION_FORGE_BASE_URL"),
        "mission-wake role must passthru MISSION_FORGE_BASE_URL"
    );
    // claude CLI must be mounted for the FRAME session
    assert!(
        parsed
            .mounts
            .iter()
            .any(|m| m.target == "/usr/local/bin/claude"),
        "mission-wake role must mount the claude CLI binary for the FRAME session"
    );
    // transcripts must be mounted read-write for the FRAME session's transcript
    assert!(
        parsed
            .mounts
            .iter()
            .any(|m| m.target == "/transcripts" && !m.readonly),
        "mission-wake role must mount /transcripts read-write for FRAME session transcripts"
    );
}
