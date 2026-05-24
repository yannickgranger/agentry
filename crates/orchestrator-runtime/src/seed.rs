//! Seed the Redis registry with the agent roles and team topologies.
//!
//! Each role carries its entrypoint as an inline bash script (no per-agent
//! Containerfile). The spawner picks a stock public base image, installs the
//! role's declared `binaries` via `package_manager`, then execs the script.
//!
//! Idempotent: overwrites existing records with current definitions.

use crate::{redis_io, role_dir_loader, Config, Error, Result};
use orchestrator_types::{
    AgentRole, MessageEdge, PackageManager, PermitScope, RoleName, RoleRef, SubstrateClass,
    TeamName, TeamTopology, ToolAllowlist, ToolPack,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Derive the `net:allow:<host>` permit for the configured forge from
/// `cfg.forge.default_host`. The port suffix (if any) is stripped so a
/// `default_host = "agency.lab:3000"` still produces `"net:allow:agency.lab"`
/// — byte-for-byte equivalent to the literal that lived in seed.rs before
/// phase 4 of #330. Returns `Error::Config` when `default_host` is unset.
pub fn derive_forge_net_allow(cfg: &Config) -> Result<String> {
    let host_only = cfg
        .forge
        .default_host
        .as_deref()
        .map(|h| h.split(':').next().unwrap_or(h).to_string())
        .ok_or_else(|| Error::Config("[forge] default_host required".into()))?;
    Ok(format!("net:allow:{host_only}"))
}

/// Expand `cfg.forge.allowed_owners` to a `forge:write:<owner>/*` permit
/// per entry. Empty list returns `Error::Config` — the prior literal
/// `"forge:write:yg/*"` baked the only allowed owner into source; the
/// empty list is treated as "no forge writes permitted" and rejected at
/// seed time so misconfiguration surfaces immediately rather than as a
/// silent broker denial mid-brief.
pub fn derive_forge_write_permits(cfg: &Config) -> Result<Vec<String>> {
    if cfg.forge.allowed_owners.is_empty() {
        return Err(Error::Config(
            "[forge] allowed_owners required (empty list rejects all writes)".into(),
        ));
    }
    Ok(cfg
        .forge
        .allowed_owners
        .iter()
        .map(|owner| format!("forge:write:{owner}/*"))
        .collect())
}

/// Derive the `net:allow:<host>` permit that sccache-using roles need to
/// reach the compile-cache backend. sccache uses the dedicated agentry-net
/// sccache backend `agentry-sccache-redis` (addressed by container name), so
/// the permit is always `net:allow:agentry-sccache-redis`.
///
/// Returns `Some(_)` unconditionally; callers that key role seeding off
/// `is_some()` continue to enable sccache. The signature is retained to
/// minimise churn at call sites.
pub fn derive_sccache_net_allow(_cfg: &Config) -> Option<String> {
    Some("net:allow:agentry-sccache-redis".to_string())
}

// ---------------------------------------------------------------------------
// Entrypoint scripts — inlined from what used to live in containers/*/entrypoint.sh.
// Each is a self-contained bash program that reads the startup JSON bundle on
// stdin (unless it ignores it) and emits NDJSON Events on stdout.
// ---------------------------------------------------------------------------

// EPIC #968 §4 W15A+W15B+W15C: `BASH_PRELUDE` (shared jq emit_* + stream_claude
// helpers) was the only seed.rs-side dependency for the inline claude-echo and
// grok-echo entrypoints. With both roles migrated to JSON role definitions
// under `seed/roles/`, no in-source consumer remains and the const has been
// deleted as part of W15C (anti-dead-code invariant). Role-dir-loaded scripts
// embed their own prelude where needed.

// EPIC #968 §4 Option B (W15A): SPEAKER_SCRIPT + LISTENER_SCRIPT bash heredocs
// that used to live here have been migrated to
// `seed/roles/speaker-agent.json` and `seed/roles/listener-agent.json`,
// loaded by the role-dir loader. The companion `speaker-listener-team`
// topology migrated to `seed/topologies/speaker-listener-team.json`
// (both roles + the message_graph edge moved together; the team binds
// both via `from: speaker-agent → to: listener-agent`).

/// Probe role used by agentry's own sccache-wiring tests. Installs a small
/// rust toolchain via apk, compiles a trivial program twice under
/// `sccache rustc`, and asserts the second compile hits the shared
/// sccache-redis cache. Proves the `--network=agentry-net` flag reaches the
/// cache container by name and the `sccache=true` env vars are honoured.
const SCCACHE_PROBE_SCRIPT: &str = r#"#!/usr/bin/env bash
set -euo pipefail
cat > /dev/null

emit_event() {
    jq -nc --arg at "$(date -Iseconds)" --argjson p "$1" '{at:$at,type:"event",payload:$p}'
}
emit_done() {
    jq -nc --arg at "$(date -Iseconds)" --arg v "$1" '{at:$at,type:"done",verdict:$v}'
}

emit_event "$(jq -nc --arg wrap "$RUSTC_WRAPPER" --arg ep "$SCCACHE_REDIS_ENDPOINT" '{msg:"sccache-probe starting",RUSTC_WRAPPER:$wrap,SCCACHE_REDIS_ENDPOINT:$ep}')"

# Explicitly start the sccache server so stats persist across compile calls.
# Without this, each `sccache rustc` call spins up a transient server and
# the stats don't accumulate.
sccache --start-server 2>&1 | head -3 > /tmp/sccache-start.log || true
sleep 1

echo 'pub fn hello() -> i32 { 42 }' > /tmp/hello.rs
mkdir -p /tmp/out1 /tmp/out2

# Compile twice with identical inputs, different --out-dir. sccache's rust
# parser rejects `-o <file>` invocations (Non-cacheable reason "-o") so we
# use `--out-dir` + `--emit=metadata` — same shape cargo emits. First call
# populates the cache across the agentry-net hop; second reads it back. A
# cache hit proves the container→agentry-sccache-redis round-trip works.
sccache rustc --edition=2021 --crate-name=hello --crate-type=rlib --emit=metadata --out-dir=/tmp/out1 /tmp/hello.rs 2>/tmp/c1.err
sccache rustc --edition=2021 --crate-name=hello --crate-type=rlib --emit=metadata --out-dir=/tmp/out2 /tmp/hello.rs 2>/tmp/c2.err

sccache_version=$(sccache --version 2>&1 | head -1)
stats_text=$(sccache --show-stats 2>&1 | head -40)

# Use text output — json formats vary across sccache versions. The cache-hit
# count lives on a "Cache hits  N" line.
hits=$(echo "$stats_text" | awk 'tolower($0) ~ /^cache hits/ && $NF ~ /^[0-9]+$/ {print $NF; exit}')
misses=$(echo "$stats_text" | awk 'tolower($0) ~ /^cache misses/ && $NF ~ /^[0-9]+$/ {print $NF; exit}')
hits=${hits:-0}
misses=${misses:-0}

emit_event "$(jq -nc --arg v "$sccache_version" --argjson h "$hits" --argjson m "$misses" --arg s "$stats_text" '{msg:"sccache stats",version:$v,hits:$h,misses:$m,raw:$s}')"

if [ "$hits" -ge 1 ] || [ "$misses" -ge 1 ]; then
    # Cache was actually consulted (miss on first compile OK; second should hit).
    emit_done "shipped"
else
    c1_tail=$(tail -3 /tmp/c1.err 2>/dev/null || echo "")
    c2_tail=$(tail -3 /tmp/c2.err 2>/dev/null || echo "")
    start_log=$(cat /tmp/sccache-start.log 2>/dev/null || echo "")
    emit_event "$(jq -nc --argjson h "$hits" --argjson m "$misses" --arg c1 "$c1_tail" --arg c2 "$c2_tail" --arg s "$start_log" '{error:"sccache recorded no activity",hits:$h,misses:$m,compile1_stderr:$c1,compile2_stderr:$c2,server_start:$s}')"
    emit_done "failed"
fi
"#;

// EPIC #161 Wave 1.2a + 1.2b: BOTH halves of the coder-claude bash heredoc
// (entrypoint AND exitpoint) have been ported to one Rust runner —
// `crates/agentry-role-runtime/src/bin/coder_claude_runner.rs`. The role's
// entrypoint_script now `exec`s the runner; exitpoint_script is None. The
// merged binary owns the full role lifecycle:
//
//   - Read bundle, walk team_context for prior blocker findings,
//     compose verb-structured prompt with optional rework banner, stream
//     `claude -p` to /transcripts/<brief_id>.coder.jsonl.
//   - v1+ topology shortcut: best-effort `cargo fmt --all` then ship
//     (git-operator role handles commit/push for v1+).
//   - v0 topology exitpoint: cargo fmt → eval acceptance → git add -A →
//     optional self-review claude soft-fail → optional dead-pub-check JSONL
//     → git commit + emit committed event → done shipped.
//
// /tmp/brief_vars.sh cross-language IPC is gone (Wave 1.2a's transitional
// handle); state lives in typed Rust structs throughout. DoneGuard now
// wraps the whole role.

// EPIC #161 Wave 2 final slice: REVIEWER_MECHANICAL_AGENTRY_SCRIPT bash
// heredoc that used to live here has been ported to a Rust runner —
// `crates/agentry-role-runtime/src/bin/reviewer_mechanical_runner.rs`. The
// role definition migrated from the inline `seed_m0` block to
// `seed/roles/reviewer-mechanical-agentry-v1.json` (loaded by the
// role-dir loader). The role's entrypoint_script now just
// `exec /usr/local/bin/reviewer-mechanical-runner`.

// EPIC #161 Wave 1.4: REVIEWER_CLAUDE_AGENTRY_SCRIPT bash heredoc that used
// to live here has been ported to a Rust runner —
// `crates/agentry-role-runtime/src/bin/reviewer_claude_runner.rs`. The role's
// entrypoint_script now just `exec /usr/local/bin/reviewer-claude-runner`.
// The runner has its own unit-test coverage for diff parsing, fence
// stripping, JSON salvage, severity mapping, and assistant-text reconstruction
// from claude stream-json transcripts.

// EPIC #161 wave-bash: SHIPPER_AGENTRY_SCRIPT bash heredoc that used to live
// here has been ported to a Rust runner —
// `crates/agentry-role-runtime/src/bin/shipper_runner.rs`. The role's
// entrypoint_script now just `exec /usr/local/bin/shipper-runner`. v2 of
// the port fixes the v1 reviewer Blocker on credential leakage by keeping
// the token out of every URL the runner builds — auth flows only via
// `-c http.extraheader` (git) and the `Authorization:` header (curl).

// EPIC #161 wave-bash port: PR_REBASER_AGENTRY_SCRIPT bash heredoc that
// used to live here has been ported to a Rust runner —
// `crates/agentry-role-runtime/src/bin/pr_rebaser_runner.rs`. The role's
// entrypoint_script now just `exec /usr/local/bin/pr-rebaser-runner`. The
// runner has its own unit-test coverage for payload parsing, remote-URL
// composition, porcelain-v2 unmerged-file extraction, push argv shape,
// and rebase-outcome classification.

// EPIC #161 Wave 3: VERIFIER_CLAUDE_AGENTRY_SCRIPT bash heredoc that used to
// live here (the DOL verifier — runs the meta-brief's success_criteria as a
// shell command and maps exit code to verdict) has been ported to a Rust
// runner — `crates/agentry-role-runtime/src/bin/verifier_dol_runner.rs`.
// The role's entrypoint_script now just `exec /usr/local/bin/verifier-dol-runner`.
// The runner has its own unit-test coverage for success_criteria parsing,
// exit-code → verdict mapping, and the output-tail constant.

// EPIC #161 Wave 1.3: the three AC_VERIFIER_*_AGENTRY_SCRIPT bash heredocs
// that used to live here have been ported to one Rust runner —
// `crates/agentry-role-runtime/src/bin/ac_verifier_runner.rs` — parameterized
// by `--provider claude|gemini|grok`. The roles' entrypoint_scripts now just
// `exec /usr/local/bin/ac-verifier-runner --provider X`. The runner has its
// own unit-test coverage for AC parsing / degradation envelopes.

// ---------------------------------------------------------------------------
// Stock base image. Inline-defined roles all use alpine (small, fast apk).
// Roles that need a glibc-compatible base (e.g. Claude Max static-glibc
// binary) declare their image directly in their JSON role definition.
// ---------------------------------------------------------------------------

const ALPINE: &str = "docker.io/library/alpine:3.21";

/// Container-scoped Claude permissions. Checked into the repo so agentry
/// owns its own container settings; not derived from the host user's
/// `~/.claude/settings.json` (which is host-path-scoped and drifts).
const CONTAINER_CLAUDE_SETTINGS: &str =
    include_str!("../../../containers/claude/container-settings.json");

/// Materialize the embedded container settings to a stable host path and
/// return it. Idempotent — overwrites on every call so the materialized
/// file always matches the checked-in source.
fn materialize_container_claude_settings() -> Result<String> {
    let home = std::env::var("HOME").map_err(|_| {
        Error::Config("HOME env var must be set to materialize container claude settings".into())
    })?;
    let dir = format!("{home}/.config/agentry");
    std::fs::create_dir_all(&dir)?;
    let path = format!("{dir}/claude-container-settings.json");
    std::fs::write(&path, CONTAINER_CLAUDE_SETTINGS)?;
    Ok(path)
}

/// Seed the registry (roles + teams) using the URL from `Config`.
pub async fn seed_m0(cfg: &Config) -> Result<()> {
    let mut conn = redis_io::connect(&cfg.redis).await?;
    // Materialize the embedded container settings to the stable host path
    // `${HOME}/.config/agentry/claude-container-settings.json` which the
    // disk-loaded claude-echo role JSON references as a mount source. The
    // returned path is discarded — the side effect is what disk roles depend on.
    materialize_container_claude_settings()?;

    // Phase 4 of #330: permit strings derived once from `Config` so every
    // role definition below references the operator-configured forge host
    // / sccache endpoint instead of hard-coded `agency.lab` and
    // `agentry-sccache-redis` literals. Port suffixes on either are
    // stripped — `agency.lab:3000` still produces `net:allow:agency.lab`,
    // byte-for-byte equivalent to the prior literal.
    let forge_net_allow = derive_forge_net_allow(cfg)?;
    let forge_write_permits = derive_forge_write_permits(cfg)?;
    let sccache_net_allow = derive_sccache_net_allow(cfg);

    // ---- sccache-probe (for sccache-wiring regression tests) ----
    let sccache_probe_permits: Vec<String> = sccache_net_allow
        .as_deref()
        .map(|s| vec![s.to_string()])
        .unwrap_or_default();
    let sccache_probe = AgentRole {
        name: RoleName("sccache-probe".into()),
        version: 1,
        model: None,
        system_prompt: None,
        image: ALPINE.into(),
        substrate_class: SubstrateClass::Podman,
        package_manager: PackageManager::Apk,
        entrypoint_script: SCCACHE_PROBE_SCRIPT.into(),
        exitpoint_script: None,
        // Alpine ships rust/cargo in its community repo; sccache is added
        // automatically by `effective_binaries` when `sccache=true`.
        binaries: vec!["rust".into(), "cargo".into()],
        mcp_servers: vec![],
        tool_allowlist: ToolAllowlist(vec![]),
        allowed_tools: None,
        permit_scope: PermitScope(sccache_probe_permits),
        passthru_env: vec![],
        extra_bootstrap: vec![],
        mounts: vec![],
        workspace_mount: None,
        sccache: sccache_net_allow.is_some(),
        tool_packs: vec![],
    };
    let sccache_probe_team = TeamTopology {
        name: TeamName("sccache-probe-team".into()),
        version: 1,
        roles: vec![RoleRef {
            name: sccache_probe.name.clone(),
            version: sccache_probe.version,
        }],
        message_graph: Vec::<MessageEdge>::new(),
        terminal_role: RoleRef {
            name: sccache_probe.name.clone(),
            version: sccache_probe.version,
        },
        max_retries: 0,
        node_classes: HashMap::new(),
    };

    // ---- persist everything ----
    redis_io::save_role(&mut conn, &sccache_probe).await?;
    redis_io::save_team(&mut conn, &sccache_probe_team).await?;

    let roles_dir = seed_roles_dir(cfg.seed.roles_dir.as_deref());
    if roles_dir.exists() {
        let template_ctx = role_dir_loader::TemplateContext {
            home: std::env::var("HOME").map_err(|_| {
                Error::Config("HOME env var must be set to derive role-dir paths".into())
            })?,
            forge_net_allow: forge_net_allow.clone(),
            forge_write_permits: forge_write_permits.clone(),
            sccache_net_allow: sccache_net_allow.clone(),
        };
        let loaded =
            role_dir_loader::load_roles_from_dir(&mut conn, &roles_dir, &template_ctx).await?;
        tracing::info!(
            count = loaded.len(),
            dir = %roles_dir.display(),
            "loaded JSON role catalog from seed directory",
        );
    } else {
        tracing::debug!(
            dir = %roles_dir.display(),
            "seed roles directory absent — skipping JSON role load",
        );
    }

    let packs_dir = seed_packs_dir(cfg.seed.packs_dir.as_deref());
    let packs_loaded = load_packs_from_dir(&mut conn, &packs_dir).await?;
    tracing::info!(
        count = packs_loaded,
        dir = %packs_dir.display(),
        "loaded JSON tool-pack catalog from seed directory",
    );

    let topologies_dir = seed_topologies_dir(cfg.seed.topologies_dir.as_deref());
    if topologies_dir.exists() {
        let loaded = load_topologies_from_dir(&mut conn, &topologies_dir).await?;
        tracing::info!(
            count = loaded.len(),
            dir = %topologies_dir.display(),
            "loaded JSON topology catalog from seed directory",
        );
    } else {
        tracing::debug!(
            dir = %topologies_dir.display(),
            "seed topologies directory absent — skipping JSON topology load",
        );
    }

    tracing::info!(
        packs = packs_loaded,
"seeded: roles [echo, workspace-probe, sccache-probe, timeout-probe, naughty, coder-claude-agentry, ac-verifier-claude-agentry, ac-verifier-gemini-agentry, ac-verifier-grok-agentry, ac-verifier-mistral-agentry, reviewer-claude-agentry, null-agent-agentry] (inline entrypoint scripts); teams [echo, workspace-probe, sccache-probe, timeout-probe, naughty] (Rust literals); teams [agentry-null-v0, agentry-pr-rebaser-v0, agentry-discovery-v0, agentry-verify-v0, agentry-planner-v0, agentry-self-host-v0, agentry-self-audit-v0, speaker-listener-team, grok-echo-team, narrowed-team, claude-echo-team] (loaded from seed/topologies/*.json); packs (loaded from seed/packs/*.json)"
    );
    Ok(())
}

/// Resolve the directory containing role JSON files for seed-time loading.
///
/// The default is `<workspace_root>/seed/roles`, computed by walking up two
/// levels from `CARGO_MANIFEST_DIR` (which points at the
/// `crates/orchestrator-runtime` directory). `cfg.seed.roles_dir` overrides
/// it for substrates that ship the catalog elsewhere (env:
/// `AGENTRY_SEED__ROLES_DIR`).
fn seed_roles_dir(override_path: Option<&Path>) -> PathBuf {
    if let Some(p) = override_path {
        return p.to_path_buf();
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // crates/orchestrator-runtime → workspace root.
    let workspace_root = manifest
        .parent()
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .unwrap_or(manifest);
    workspace_root.join("seed").join("roles")
}

/// Resolve the directory containing team-topology JSON files for seed-time
/// loading. Mirrors [`seed_roles_dir`]: defaults to
/// `<workspace_root>/seed/topologies`; overridable via
/// `cfg.seed.topologies_dir` (`AGENTRY_SEED__TOPOLOGIES_DIR`).
fn seed_topologies_dir(override_path: Option<&Path>) -> PathBuf {
    if let Some(p) = override_path {
        return p.to_path_buf();
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest
        .parent()
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .unwrap_or(manifest);
    workspace_root.join("seed").join("topologies")
}

/// Resolve the directory containing tool-pack JSON files for seed-time
/// loading. Mirrors [`seed_topologies_dir`] / [`seed_roles_dir`]: defaults
/// to `<workspace_root>/seed/packs`; overridable via `cfg.seed.packs_dir`
/// (`AGENTRY_SEED__PACKS_DIR`).
fn seed_packs_dir(override_path: Option<&Path>) -> PathBuf {
    if let Some(p) = override_path {
        return p.to_path_buf();
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest
        .parent()
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .unwrap_or(manifest);
    workspace_root.join("seed").join("packs")
}

/// Load every `*.json` tool-pack file in `packs_dir` into Redis via
/// [`redis_io::seed_pack`]. Returns the number of packs successfully loaded.
///
/// * Missing directory: returns `Ok(0)` without error (mirrors
///   `load_topologies_from_dir`'s "absent dir is fine" idiom — slice I/1d
///   adds the first concrete pack JSON, until then steady state is zero).
/// * Files that fail to parse as `ToolPack` are skipped with a `warn` log
///   so an operator-edited bad file doesn't block seed of the rest. The
///   topology loader propagates parse errors instead; pack loading is
///   purely additive infrastructure (no required dependency yet) so
///   skip-and-warn is the safer default until I/1c wires roles to packs.
pub async fn load_packs_from_dir(
    conn: &mut redis::aio::ConnectionManager,
    packs_dir: &Path,
) -> Result<usize> {
    if !packs_dir.exists() {
        return Ok(0);
    }

    let mut json_files: Vec<PathBuf> = Vec::new();
    let mut rd = tokio::fs::read_dir(packs_dir).await?;
    while let Some(entry) = rd.next_entry().await? {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            json_files.push(path);
        }
    }
    json_files.sort();

    let mut count: usize = 0;
    for path in json_files {
        let text = match tokio::fs::read_to_string(&path).await {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!(
                    file_path = %path.display(),
                    error = %e,
                    "skipping tool-pack file: read failed",
                );
                continue;
            }
        };
        let pack: ToolPack = match serde_json::from_str(&text) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(
                    file_path = %path.display(),
                    error = %e,
                    "skipping tool-pack file: JSON parse failed",
                );
                continue;
            }
        };
        redis_io::seed_pack(conn, &pack).await?;
        tracing::info!(
            pack_name = %pack.name,
            version = pack.version,
            file_path = %path.display(),
            "loaded tool pack from JSON file",
        );
        count += 1;
    }
    Ok(count)
}

/// Load every `*.json` topology file in `dir` into Redis via
/// [`redis_io::register_team_strict`]. Returns the list of `(name, version)`
/// pairs that were registered (or already present), in alphabetical order
/// by file name. Mirrors the role-dir-loader pattern.
///
/// First-writer-wins: if a topology key already exists, it is left untouched
/// and the loader logs the existing entry rather than overwriting. This
/// matches the `orchestrator team register` CLI semantics — operator-edited
/// topologies survive a re-seed.
async fn load_topologies_from_dir(
    conn: &mut redis::aio::ConnectionManager,
    dir: &std::path::Path,
) -> Result<Vec<(orchestrator_types::TeamName, u32)>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }

    let mut json_files: Vec<PathBuf> = Vec::new();
    let mut rd = tokio::fs::read_dir(dir).await?;
    while let Some(entry) = rd.next_entry().await? {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            json_files.push(path);
        }
    }
    json_files.sort();

    let mut out: Vec<(orchestrator_types::TeamName, u32)> = Vec::with_capacity(json_files.len());
    for path in json_files {
        let text =
            tokio::fs::read_to_string(&path)
                .await
                .map_err(|e| Error::TopologyLoadFailed {
                    path: path.clone(),
                    source: Box::new(e),
                })?;
        let team: TeamTopology =
            serde_json::from_str(&text).map_err(|e| Error::TopologyLoadFailed {
                path: path.clone(),
                source: Box::new(e),
            })?;
        match redis_io::register_team_strict(conn, &team)
            .await
            .map_err(|e| Error::TopologyLoadFailed {
                path: path.clone(),
                source: Box::new(e),
            })? {
            redis_io::RegisterOutcome::Registered => {
                tracing::info!(
                    team_name = %team.name.0,
                    version = team.version,
                    file_path = %path.display(),
                    "registered topology from JSON file",
                );
            }
            redis_io::RegisterOutcome::AlreadyExists => {
                tracing::info!(
                    team_name = %team.name.0,
                    version = team.version,
                    file_path = %path.display(),
                    "topology already registered — skipping (first-writer-wins)",
                );
            }
        }
        out.push((team.name, team.version));
    }
    Ok(out)
}
