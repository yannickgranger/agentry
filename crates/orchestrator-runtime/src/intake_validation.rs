//! Brief-level intake validator built on top of [`anchor_resolver`].
//!
//! [`validate_brief_contract`] iterates a brief's contract assertions and
//! resolves each anchor against the local agentry workspace's cfdb keyspace
//! and `specs/concepts/` directory, returning a list of `(AssertionId,
//! reason)` pairs for any anchor that does not resolve.
//!
//! Brief-kind WARNs (`requires_contract && contract.is_none()`) are
//! intentionally OUT OF SCOPE here — that observation lives in `daemon.rs`
//! and remains log-only per B3.
//!
//! [`anchor_resolver`]: crate::anchor_resolver

use crate::anchor_resolver::{self, AnchorResolution, ResolverContext};
use crate::auth_probe;
use crate::lifecycle_ports::TraceWriter;
use crate::lifecycle_redis::RedisTraceWriter;
use async_trait::async_trait;
use orchestrator_infra::redis_io;
use orchestrator_types::contract::{AnchorKind, AssertionId};
use orchestrator_types::{
    objective_rejections_key, AgentRole, Brief, BudgetSize, CommitSha, EventKind,
    ObjectiveRejectionRecord, RoleName, TargetRepo, TeamTopology, Verdict, VerdictKind,
    VersionedRef,
};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::path::Path;
use std::process::Command;
use std::str::FromStr;

/// Typed intake-rejection error.
///
/// Brief 1b: the daemon admits a brief only when its `target_repo` parses
/// and the parsed owner is in `cfg.forge.allowed_owners`. The two pre-mint
/// gates raise these variants — there is no permissive fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntakeError {
    /// `payload.target_repo` is absent, non-string, or fails
    /// [`TargetRepo::from_str`] charset/length validation.
    ///
    /// [`TargetRepo::from_str`]: orchestrator_types::TargetRepo::from_str
    MissingTargetRepo,
    /// `target_repo.owner()` is not in `cfg.forge.allowed_owners`.
    OwnerNotAllowed { owner: String },
    /// The brief's `TaskShape::required_anchor_kinds()` names an `AnchorKind`
    /// that the brief's contract also carries, but the resolved topology has no
    /// role with that kind in `AgentRole.verified_anchor_kinds` — dispatching
    /// there would skip the anchor-coverage gate (the vacuity that hid #748).
    /// The `topology` string names the offending topology (name + version);
    /// `anchor_kind` names the uncovered required kind.
    TopologyMissingVerifier {
        topology: String,
        anchor_kind: AnchorKind,
    },
    /// `budget.size` and `budget.max_wall_seconds` are both set. They are
    /// mutually exclusive — intake resolves `size` to `max_wall_seconds`;
    /// carrying both is ambiguous and rejected.
    BudgetSizeWithExplicitSeconds,
    /// `budget.size = L` without a non-empty `budget.size_rationale`. `L`
    /// requires a rationale naming why the split-the-slice test does not
    /// apply — the guardrail that keeps presets from becoming
    /// budget-up-instead-of-split.
    BudgetSizeLMissingRationale,
}

impl std::fmt::Display for IntakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingTargetRepo => f.write_str(
                "brief intake rejected: payload.target_repo missing or fails strict validation",
            ),
            Self::OwnerNotAllowed { owner } => write!(
                f,
                "brief intake rejected: target_repo owner `{owner}` is not in [forge] allowed_owners",
            ),
            Self::TopologyMissingVerifier {
                topology,
                anchor_kind,
            } => write!(
                f,
                "brief intake rejected: topology `{topology}` has no role with `{anchor_kind:?}` in `verified_anchor_kinds`, but the brief requires {anchor_kind:?} coverage — dispatching there would skip the anchor-coverage gate (brief_contract.md)",
            ),
            Self::BudgetSizeWithExplicitSeconds => f.write_str(
                "brief intake rejected: budget.size and budget.max_wall_seconds are mutually exclusive — remove one (briefing.md ## BudgetSize)",
            ),
            Self::BudgetSizeLMissingRationale => f.write_str(
                "brief intake rejected: budget.size=L requires a non-empty budget.size_rationale naming why the slice cannot be split (briefing.md ## BudgetSize)",
            ),
        }
    }
}

impl std::error::Error for IntakeError {}

/// Map a substrate-auth [`auth_probe::ProbeError`] to the intake-reject
/// reason code written to `agentry:brief:<id>:state`. Two variants get
/// their own reason code so operators triage the right failure class:
///
/// - `BinaryNotFound` is a host MISCONFIGURATION (`claude` not on PATH) →
///   `SubstrateProbeUnrunnable` so it stops mis-presenting as an expired
///   token (the narrow split per 51d3f42).
/// - `Persistence` is a transient Redis persistence-class failure (MISCONF
///   / AOF-ENOSPC / TryAgain / ClusterDown / BusyLoading after the bounded
///   retry budget exhausted) → `SubstratePersistenceDown` so the 2026-05-27
///   disk-pressure incident (#1268) is triaged as `df -h`, not `claude
///   login`, and is not collapsed into the terminal auth-down path.
///
/// Everything else stays `SubstrateAuthDown` (timeout / non-zero-exit /
/// non-JSON can be transient API trouble rather than a misconfiguration,
/// so they are not reclassified here).
///
/// `pub fn` → no graph-specs entry; `pub` for peer-test visibility
/// (`substrate_probe_attribution_test`).
pub fn probe_reject_reason_code(err: &auth_probe::ProbeError) -> &'static str {
    match err {
        auth_probe::ProbeError::BinaryNotFound { .. } => "SubstrateProbeUnrunnable",
        auth_probe::ProbeError::Persistence { .. } => "SubstratePersistenceDown",
        auth_probe::ProbeError::CircuitBreakerOpen
        | auth_probe::ProbeError::ProbeFailed { .. }
        | auth_probe::ProbeError::AuthFailed { .. }
        | auth_probe::ProbeError::Redis(_) => "SubstrateAuthDown",
    }
}

/// Syntax-check a brief's `payload.acceptance` override as a shell command,
/// WITHOUT executing it (`sh -n -c <command>` — `-n` reads and parses but does
/// not run). Returns `Err(detail)` when the command is not valid shell (e.g. an
/// unbalanced quote → `sh -n` exits 2). `-n` checks syntax only, never command
/// existence, so a well-formed `cargo …` line a host happens to lack still
/// passes.
///
/// This is the intake fence for the #1626 class: a malformed `payload.acceptance`
/// reaches reviewer-mechanical's `sh -c "$acceptance"` and fails every rework
/// iteration (the command is in the brief payload, not the coder's diff), so the
/// brief grinds to `budget_exhausted` with the cause hidden. Catching it at
/// intake fails fast with the real reason.
///
/// `Ok(())` for an empty command (the reviewer falls back to its default) and
/// when `sh` cannot be spawned (fail-open — intake must never block on a missing
/// host shell; reviewer-mechanical re-runs the command in its own container).
///
/// `pub fn` → no graph-specs entry; `pub` for peer-test visibility.
pub fn check_acceptance_command_syntax(command: &str) -> Result<(), String> {
    if command.trim().is_empty() {
        return Ok(());
    }
    match std::process::Command::new("sh")
        .args(["-n", "-c", command])
        .stdin(std::process::Stdio::null())
        .output()
    {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(format!(
                "payload.acceptance is not a valid shell command (sh -n: {}): {command}",
                stderr.trim(),
            ))
        }
        // `sh` not on PATH / spawn failure → fail open.
        Err(_) => Ok(()),
    }
}

/// Check whether at least one role in `team` carries `kind` in its
/// `verified_anchor_kinds`. Fail-open per-role: a transient fetch error is
/// WARN-logged and the role is skipped.
async fn kind_has_verifier(
    port: &mut dyn IntakePort,
    kind: &AnchorKind,
    team: &TeamTopology,
) -> bool {
    for role_ref in &team.roles {
        match port.fetch_role(&role_ref.name, role_ref.version).await {
            Ok(role) => {
                if role.verified_anchor_kinds.contains(kind) {
                    return true;
                }
            }
            Err(e) => {
                tracing::warn!(
                    role = %role_ref.name,
                    version = role_ref.version,
                    error = %e,
                    "topology coverage gate: fetch_role failed — skipping role (fail-open)",
                );
            }
        }
    }
    false
}

/// Generic async anchor-coverage gate (C3 of RFC role-classification-inversion).
///
/// For each `k` in `required_kinds` that is also in `present_anchor_kinds`,
/// at least one resolved topology role must carry `k` in
/// `AgentRole.verified_anchor_kinds`; otherwise the brief is rejected.
/// Role resolution is via `IntakePort::fetch_role` — NOT a raw connection or
/// the retired `role_kind` string classifier. Fail-open per-role: a transient
/// fetch error is WARN-logged and the role is skipped from coverage; topology
/// vacuity is judged from the already-fetched team.
///
/// `pub async fn` → no graph-specs entry (only `pub struct/enum/trait/type`
/// are gated, per specs/dialect.md).
pub async fn topology_supports_verification(
    port: &mut dyn IntakePort,
    required_kinds: &[AnchorKind],
    present_anchor_kinds: &[AnchorKind],
    team: &TeamTopology,
) -> Result<(), IntakeError> {
    for kind in required_kinds {
        if !present_anchor_kinds.contains(kind) {
            continue;
        }
        if !kind_has_verifier(port, kind, team).await {
            return Err(IntakeError::TopologyMissingVerifier {
                topology: format!("{} v{}", team.name, team.version),
                anchor_kind: *kind,
            });
        }
    }
    Ok(())
}

/// Resolve every assertion anchor in `brief.contract` against `ctx`.
///
/// Returns `(AssertionId, reason)` pairs for anchors that did not resolve.
/// Empty vec means all anchors resolved, the brief carries no contract, or
/// the contract has no assertions.
pub fn validate_brief_contract(brief: &Brief, ctx: &ResolverContext) -> Vec<(AssertionId, String)> {
    let mut failures: Vec<(AssertionId, String)> = Vec::new();
    if let Some(contract) = brief.contract.as_ref() {
        for assertion in &contract.assertions {
            match anchor_resolver::resolve_assertion(&assertion.anchor, ctx) {
                AnchorResolution::Resolved => {}
                AnchorResolution::NotFound { reason } => {
                    failures.push((assertion.id.clone(), reason));
                }
            }
        }
    }
    failures
}

/// Brief-aware entry point: derive a per-target [`ResolverContext`] from
/// `brief.target_repo()` + a resolved [`Materialization`], then run the
/// contract validator.
///
/// Returns [`IntakeError::MissingTargetRepo`] when the brief lacks a
/// parseable `payload.target_repo` — there is no `_unknown` keyspace
/// fallback. The daemon caller treats this as a hard reject.
///
/// [`Materialization`]: crate::materialization::Materialization
pub fn validate_brief_contract_for_target(
    brief: &Brief,
    materialization: &crate::materialization::Materialization,
) -> Result<Vec<(AssertionId, String)>, IntakeError> {
    let target_repo = brief.target_repo().ok_or(IntakeError::MissingTargetRepo)?;
    let ctx = ResolverContext::for_target_repo(&target_repo.to_string(), materialization);
    Ok(validate_brief_contract(brief, &ctx))
}

/// Resolve `base_branch` to a concrete [`CommitSha`] WITHOUT cloning.
///
/// Shells out to `git ls-remote <clone_url> refs/heads/<base_branch>`, takes
/// the leading 40-character token of the first output line (`git ls-remote`
/// prints `<sha>\t<ref>`), and parses it via [`CommitSha::from_str`]. Any
/// failure — spawn error, non-zero exit, empty output, or parse error — maps
/// to `Err(reason)`. Resolving the ref this way (no clone) keeps the
/// cache-hit skip in [`materialize`] cheap.
///
/// [`materialize`]: crate::materialization::materialize
pub fn resolve_commit_sha(clone_url: &str, base_branch: &str) -> Result<CommitSha, String> {
    let output = Command::new("git")
        .args(["ls-remote", clone_url, &format!("refs/heads/{base_branch}")])
        .output()
        .map_err(|e| format!("git ls-remote spawn failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git ls-remote failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_ls_remote_sha(&stdout)
}

/// Parse the resolved [`CommitSha`] out of a `git ls-remote` stdout blob.
///
/// `git ls-remote` prints `<sha>\t<ref>` per matching ref; the leading
/// whitespace-delimited token of the first line is the 40-character commit
/// SHA. Empty output or a token that fails [`CommitSha::from_str`] maps to
/// `Err(reason)`. Split out from [`resolve_commit_sha`] so the parse path is
/// unit-testable without a live remote.
pub fn parse_ls_remote_sha(stdout: &str) -> Result<CommitSha, String> {
    let token = stdout
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().next())
        .ok_or_else(|| "git ls-remote returned empty output".to_string())?;
    CommitSha::from_str(token)
        .map_err(|e| format!("git ls-remote token {token:?} is not a valid commit sha: {e}"))
}

pub(crate) fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if file_type.is_file() {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Outcome of the intake-validation gate chain.
///
/// `Rejected` means a gate rejected the brief AND the helper has already
/// emitted the rejection event(s); the caller must `continue` the intake
/// loop. `Accept` means every gate passed; the caller proceeds to
/// materialize + dispatch.
#[derive(Debug)]
pub(crate) enum IntakeOutcome {
    /// All gates passed — caller proceeds to materialize+dispatch.
    Accept,
    /// At least one gate rejected. The helper has ALREADY emitted the
    /// rejection event(s). Caller must `continue` the intake loop.
    Rejected,
}

/// Port abstraction over the Redis-shaped intake-validation
/// dependencies. Closes RFC v4 council CP-5's deferred port-purity
/// concern (#1041): `validate_intake` and `validate_intake_full` no
/// longer take `&mut ConnectionManager` in their signatures; the
/// production composition root constructs [`RedisIntakeAdapter`]
/// once per intake-loop iteration and threads it through.
///
/// The five methods cover every Redis-shaped operation the intake
/// validators perform:
///
///  - `check_substrate_auth` — `auth_probe::check_substrate_auth`
///    delegate (cached Anthropic API probe + circuit breaker).
///  - `emit_intake_reject` — `intake_validation::emit_intake_reject` delegate
///    (verdict + trace + terminal state triple).
///  - `emit_brief_rejected` — `intake_validation::emit_brief_rejected` delegate
///    (specialised intake_reject wrapper for typed `IntakeError`).
///  - `fetch_team` — `redis_io::fetch_team` delegate (gate-5 team
///    topology resolution).
///  - `fetch_role` — `redis_io::fetch_role` delegate (gate-5 per-role
///    `verified_anchor_kinds` resolution for the anchor-coverage check).
///
/// Test doubles in `tests/intake_validation_port_test.rs` (not
/// shipped in this PR — future slice) can implement this trait
/// without spinning up Redis, closing the council's deferred
/// integration-coverage concern.
#[async_trait]
pub trait IntakePort: Send + Sync {
    async fn check_substrate_auth(
        &mut self,
    ) -> Result<auth_probe::ProbeOutcome, auth_probe::ProbeError>;
    async fn emit_intake_reject(
        &mut self,
        brief: &Brief,
        reason_code: &str,
        detail: String,
        rejected_target_repo: Option<&TargetRepo>,
    );
    async fn emit_brief_rejected(
        &mut self,
        brief: &Brief,
        err: &IntakeError,
        rejected_target_repo: Option<&TargetRepo>,
    );
    async fn fetch_team(&mut self, r: &VersionedRef) -> orchestrator_infra::Result<TeamTopology>;
    /// Fetch a single role by `(name, version)` — used by the topology
    /// anchor-coverage gate to read `AgentRole.verified_anchor_kinds` without
    /// taking a raw `&mut ConnectionManager`.
    async fn fetch_role(
        &mut self,
        name: &RoleName,
        version: u32,
    ) -> orchestrator_infra::Result<AgentRole>;
}

/// Production [`IntakePort`] adapter — wraps a Redis
/// `ConnectionManager` and delegates each method to the established
/// free-fn helpers (`auth_probe::check_substrate_auth`,
/// `intake_validation::emit_intake_reject`, `intake_validation::emit_brief_rejected`,
/// `redis_io::fetch_team`). The adapter owns a per-instance
/// `ConnectionManager` — cheap clone of the Arc-multiplexed
/// connection, mirroring the CP-8 RedisTraceWriter pattern.
pub struct RedisIntakeAdapter {
    conn: ConnectionManager,
}

impl RedisIntakeAdapter {
    /// Construct from a `ConnectionManager`. The composition root
    /// (daemon::run's intake loop) clones its `conn` per iteration
    /// and hands the clone here; same arc-refcount-bump shape as
    /// every other per-brief adapter in this crate.
    #[must_use]
    pub fn new(conn: ConnectionManager) -> Self {
        Self { conn }
    }
}

#[async_trait]
impl IntakePort for RedisIntakeAdapter {
    async fn check_substrate_auth(
        &mut self,
    ) -> Result<auth_probe::ProbeOutcome, auth_probe::ProbeError> {
        auth_probe::check_substrate_auth(&mut self.conn).await
    }
    async fn emit_intake_reject(
        &mut self,
        brief: &Brief,
        reason_code: &str,
        detail: String,
        rejected_target_repo: Option<&TargetRepo>,
    ) {
        emit_intake_reject(
            &mut self.conn,
            brief,
            reason_code,
            detail,
            rejected_target_repo,
        )
        .await;
    }
    async fn emit_brief_rejected(
        &mut self,
        brief: &Brief,
        err: &IntakeError,
        rejected_target_repo: Option<&TargetRepo>,
    ) {
        emit_brief_rejected(&mut self.conn, brief, err, rejected_target_repo).await;
    }
    async fn fetch_team(&mut self, r: &VersionedRef) -> orchestrator_infra::Result<TeamTopology> {
        orchestrator_infra::redis_io::fetch_team(&mut self.conn, r).await
    }
    async fn fetch_role(
        &mut self,
        name: &RoleName,
        version: u32,
    ) -> orchestrator_infra::Result<AgentRole> {
        orchestrator_infra::redis_io::fetch_role(&mut self.conn, name, version).await
    }
}

/// Gate 1c — Budget-size structural validation (local, pre-network).
/// Returns `Some(IntakeError)` when the brief must be rejected; `None` when clean.
///   1. `size` + `max_wall_seconds` are mutually exclusive.
///   2. `size = L` requires a non-empty `size_rationale`.
fn budget_size_gate(brief: &Brief) -> Option<IntakeError> {
    let size = brief.budget.size?;
    if brief.budget.max_wall_seconds.is_some() {
        return Some(IntakeError::BudgetSizeWithExplicitSeconds);
    }
    if matches!(size, BudgetSize::L) {
        let rationale = brief.budget.size_rationale.as_deref().unwrap_or("");
        if rationale.trim().is_empty() {
            return Some(IntakeError::BudgetSizeLMissingRationale);
        }
    }
    None
}

/// Run the intake validation gate chain.
///
/// Returns `Rejected` after emitting the appropriate intake-reject event;
/// the caller must `continue` the intake loop. Returns `Accept` only if
/// every gate passes — the caller then proceeds to materialize +
/// dispatch.
///
/// Infra errors (Redis, etc.) propagate via `Result::Err`.
///
/// Gates run in this order (short-circuit on first failure):
///   1. Behavior-anchor WARN (log-only; never rejects in this slice).
///   2. Substrate-auth probe (`auth_probe::check_substrate_auth`).
///   3. `brief.target_repo()` extraction.
///   4. `cfg.forge.allowed_owners` membership.
///   5. Topology anchor-coverage gate
///      (`topology_supports_verification` against the resolved team +
///      per-role `fetch_role`; on `fetch_team` error the gate is skipped
///      with a WARN — the downstream `handle_brief` produces the canonical
///      team-resolution error).
///
/// `pub(crate)` so the helper composes the `intake_validation::*` surface
/// internally; consistent with W11A `boot` / W11B `fan_out_runs`
/// precedent. Not part of the published spec surface.
pub(crate) async fn validate_intake(
    port: &mut dyn IntakePort,
    cfg: &orchestrator_infra::Config,
    brief: &Brief,
) -> orchestrator_infra::Result<IntakeOutcome> {
    // Collect the AnchorKinds present in the brief's contract — used for
    // Gate 1 WARN and Gate 5 coverage check.
    let present_anchor_kinds: Vec<AnchorKind> = brief
        .contract
        .as_ref()
        .map(|c| c.assertions.iter().map(|a| a.anchor.kind()).collect())
        .unwrap_or_default();
    // Gate 1 — Behavior-anchor WARN. WARN only; a future slice rejects.
    if brief
        .kind
        .map(|k| k.requires_behavior_anchor())
        .unwrap_or(false)
        && !present_anchor_kinds.contains(&AnchorKind::Behavior)
    {
        tracing::warn!(
            brief = %brief.id,
            kind = ?brief.kind,
            "brief kind requires a Behavior anchor but the contract carries none — log-only observation; future slice will reject at intake",
        );
    }
    // Gate 1b — Acceptance-command syntax (local, pre-network). A malformed
    // per-brief `payload.acceptance` override (e.g. an unbalanced quote) makes
    // reviewer-mechanical's `sh -c "$acceptance"` fail with a shell syntax
    // error on EVERY rework iteration — the command lives in the brief payload,
    // not the coder's diff, so no coder rework can fix it; the brief grinds to
    // budget_exhausted with the cause hidden behind a generic acceptance_failed
    // (#1626). Reject the unwinnable brief here (intake fence #4) rather than
    // dispatching it. Only the per-brief override is checked — the profile's
    // `acceptance.default` is operator config validated at profile authoring.
    // The check is a local `sh -n` (syntax only, no exec, no network), so it
    // precedes the substrate-auth probe.
    if let Some(acceptance) = brief.payload.get("acceptance").and_then(|v| v.as_str()) {
        if let Err(detail) = check_acceptance_command_syntax(acceptance) {
            tracing::warn!(
                brief = %brief.id,
                detail = %detail,
                "intake-reject: payload.acceptance is not a valid shell command — brief will not be spawned (no coder rework can fix a malformed acceptance command)",
            );
            port.emit_intake_reject(brief, "malformed_acceptance_command", detail, None)
                .await;
            return Ok(IntakeOutcome::Rejected);
        }
    }
    // Gate 1c — Budget-size mutual-exclusion + L-rationale (local, pre-network).
    // Rejecting here (before the substrate-auth probe) prevents a
    // structurally invalid brief from burning a network hop and lets
    // the captain see the schema error immediately.
    if let Some(err) = budget_size_gate(brief) {
        port.emit_brief_rejected(brief, &err, None).await;
        return Ok(IntakeOutcome::Rejected);
    }
    // Gate 2 — Substrate-auth probe. The first NETWORK precondition (Gate 1b's
    // local syntax check precedes it). If the host
    // `claude` CLI cannot reach the Anthropic API the whole topology
    // (coder, ac-verifiers, reviewer-claude) will 401 mid-flight
    // and burn ~$0.85 of cache-read tokens per brief. The probe
    // is a cheap Haiku-4.5 round-trip, cached 60s, with a 3-strikes
    // circuit breaker. See `auth_probe.rs` and
    // `specs/concepts/intake_validation.md`.
    if let Err(probe_err) = port.check_substrate_auth().await {
        // Mirror the brief-1b intake-reject triple: verdict + trace
        // event + terminal BriefStateRecord. Going through the
        // shared `emit_intake_reject` helper keeps the substrate-auth
        // path from diverging from the contract-anchor path (closes
        // the orphan-accumulation source #625 left open).
        let reason_code = probe_reject_reason_code(&probe_err);
        let detail = format!("intake-reject: substrate-auth-probe failed — {probe_err:?}");
        tracing::warn!(
            brief = %brief.id,
            error = ?probe_err,
            reason_code,
            "intake-reject: substrate auth probe failed — brief will not be spawned",
        );
        port.emit_intake_reject(brief, reason_code, detail, None)
            .await;
        return Ok(IntakeOutcome::Rejected);
    }
    // Gate 3 — target_repo extraction. Brief 1b pre-mint gate. Two
    // failures land here: payload.target_repo missing, or rejected by
    // `TargetRepo::from_str` charset validation (closes G3:
    // token-fragment injection).
    let target_repo = match brief.target_repo() {
        Some(t) => t,
        None => {
            port.emit_brief_rejected(brief, &IntakeError::MissingTargetRepo, None)
                .await;
            return Ok(IntakeOutcome::Rejected);
        }
    };
    // Gate 4 — allowed_owners. Defense-in-depth pre-permit gate; the
    // permit-broker `forge:write` enforcement remains downstream.
    if !cfg
        .forge
        .allowed_owners
        .iter()
        .any(|o| o == target_repo.owner())
    {
        let err = IntakeError::OwnerNotAllowed {
            owner: target_repo.owner().to_string(),
        };
        port.emit_brief_rejected(brief, &err, Some(&target_repo))
            .await;
        return Ok(IntakeOutcome::Rejected);
    }
    // Gate 5 — Anchor-coverage gate (RFC role-classification-inversion §4 C3).
    // For each AnchorKind required by the brief's TaskShape that the brief's
    // contract also carries, at least one topology role must list that kind in
    // `AgentRole.verified_anchor_kinds` (resolved via IntakePort::fetch_role).
    // Gate only applies when the team resolves; on fetch_team error we WARN and
    // fall through so handle_brief's downstream team validation produces the
    // canonical error. Fail-open per-role mirrors the fetch_team fall-through.
    let required_kinds = brief.kind.map(|k| k.required_anchor_kinds()).unwrap_or(&[]);
    match port.fetch_team(&brief.topology).await {
        Ok(team) => {
            if let Err(e) =
                topology_supports_verification(port, required_kinds, &present_anchor_kinds, &team)
                    .await
            {
                port.emit_brief_rejected(brief, &e, None).await;
                return Ok(IntakeOutcome::Rejected);
            }
        }
        Err(e) => {
            tracing::warn!(
                brief = %brief.id,
                error = %e,
                "anchor-coverage gate skipped: fetch_team failed — handle_brief's downstream team validation produces the canonical team-resolution error",
            );
        }
    }
    Ok(IntakeOutcome::Accept)
}

/// Spec-anchor type for `specs/concepts/intake_validation.md ## ValidateIntakeFull`.
/// The gate-chain function stays `pub(crate)` per council CP-5 so that
/// `&mut ConnectionManager` never leaks through a pub signature; this
/// empty struct satisfies the graph-specs heading↔pub-type gate.
pub struct ValidateIntakeFull;

/// Full intake validation: runs the gate-1..5 chain via
/// [`validate_intake`] and, on `Accept`, runs the post-Accept gate-6
/// anchor-validation against materialized cfdb. Returns `Accept` only
/// when every gate (1-6) passes; returns `Rejected` (after emitting the
/// appropriate intake-reject side-effects) on any failure.
///
/// RFC v4 step 8: extracts the gate-6 block from `daemon::run`'s body
/// so the intake-validation bounded context owns the full gate chain
/// end-to-end. `validate_intake` STAYS `pub(crate)` per council CP-5
/// so its `&mut ConnectionManager` does not leak through a
/// spec-anchored `pub` signature.
///
/// `pub(crate)` matches `validate_intake` — same visibility, same
/// rationale (the helper composes the `intake_validation::*` surface
/// for the daemon caller; no cross-crate consumer).
pub(crate) async fn validate_intake_full(
    port: &mut dyn IntakePort,
    cfg: &orchestrator_infra::Config,
    brief: &orchestrator_types::Brief,
) -> orchestrator_infra::Result<IntakeOutcome> {
    match validate_intake(port, cfg, brief).await? {
        IntakeOutcome::Rejected => return Ok(IntakeOutcome::Rejected),
        IntakeOutcome::Accept => {}
    }

    // Post-Accept gate-6 — anchor validation. Re-extract target_repo.
    // `validate_intake.Accept` is the contractual guarantee that
    // `brief.target_repo()` is `Some(_)`; a `None` here is a logic
    // gap (gate-3 should have caught it). Emit a structured rejection
    // rather than panicking so the listener survives the invariant
    // violation (per specs/concepts/intake_validation.md ## ValidateIntakeFull).
    let target_repo = match brief.target_repo() {
        Some(t) => t,
        None => {
            tracing::error!(
                brief = %brief.id,
                "intake: post-Accept target_repo absent — logic gap; emitting MissingTargetRepo rejection",
            );
            port.emit_brief_rejected(brief, &IntakeError::MissingTargetRepo, None)
                .await;
            return Ok(IntakeOutcome::Rejected);
        }
    };

    let Some(contract) = brief.contract.as_ref() else {
        // No contract — gate-6 is a no-op (B3 WARN already logged
        // upstream; this slice does not flip to a reject).
        return Ok(IntakeOutcome::Accept);
    };

    let assertion_count = contract.assertions.len();
    let materialization =
        crate::materialization::materialize_for_brief(brief, cfg, &target_repo).await;
    let failures = match &materialization {
        Some(m) => match validate_brief_contract_for_target(brief, m) {
            Ok(f) => f,
            Err(err) => {
                port.emit_brief_rejected(brief, &err, Some(&target_repo))
                    .await;
                return Ok(IntakeOutcome::Rejected);
            }
        },
        None => contract
            .assertions
            .iter()
            .map(|a| {
                (
                    a.id.clone(),
                    "repo materialization unavailable — anchor unresolved".to_string(),
                )
            })
            .collect(),
    };

    if failures.is_empty() {
        tracing::info!(
            brief = %brief.id,
            assertions_resolved = assertion_count,
            "intake: all contract anchors resolved",
        );
        Ok(IntakeOutcome::Accept)
    } else {
        let detail = format!(
            "intake-reject: anchor unresolved — {} of {} assertions failed: {}",
            failures.len(),
            assertion_count,
            failures
                .iter()
                .map(|(id, why)| format!("{id}={why}"))
                .collect::<Vec<_>>()
                .join("; ")
        );
        // Spec mandate (specs/concepts/intake_validation.md): every
        // intake-reject path emits the full triple — verdict +
        // BriefRejected trace event + terminal `:state` record — via
        // the shared `emit_intake_reject` helper, so the orphan-detector
        // and `cleanup_brief_at` cannot diverge between gates. The
        // prior open-coded `append_verdict` alone was the
        // orphan-accumulation regression that #625 closed for the other
        // gates but left open here.
        port.emit_intake_reject(brief, "AnchorUnresolved", detail, Some(&target_repo))
            .await;
        Ok(IntakeOutcome::Rejected)
    }
}

/// Record an objective rejection best-effort when the rejected brief carries
/// the `issue_number` provenance join key
/// (`INV-mission-rejection-feedback`, `specs/concepts/mission.md`).
///
/// RPUSH-appends a JSON-serialized [`ObjectiveRejectionRecord`] to
/// `agentry:mission:{slug}:objective:{issue_number}:rejections`.
/// A write failure is logged and never propagated — the reject is the
/// primary effect; this record is the observer.
///
/// No-op when the brief does not carry both a parseable
/// `payload.target_repo` and a `payload.issue_number` (so non-mission
/// briefs are silently skipped).
async fn record_objective_rejection_best_effort(
    conn: &mut ConnectionManager,
    brief: &Brief,
    reason_kind: &str,
) {
    let Some(issue_number) = brief.payload.get("issue_number").and_then(|v| v.as_u64()) else {
        return;
    };
    let Some(target_repo) = brief.target_repo() else {
        return;
    };
    let slug = target_repo.slug();
    let record = ObjectiveRejectionRecord {
        brief_id: brief.id.clone(),
        reason_kind: reason_kind.to_string(),
        rejected_at: orchestrator_types::now(),
    };
    let key = objective_rejections_key(&slug, issue_number);
    let json = match serde_json::to_string(&record) {
        Ok(j) => j,
        Err(e) => {
            tracing::warn!(
                brief = %brief.id,
                error = %e,
                "objective-rejection-record: serialize failed (best-effort)",
            );
            return;
        }
    };
    if let Err(e) = conn.rpush::<_, _, ()>(&key, json).await {
        tracing::warn!(
            brief = %brief.id,
            issue_number,
            target_repo = %slug,
            error = %e,
            "objective-rejection-record: RPUSH failed (best-effort)",
        );
    } else {
        tracing::debug!(
            brief = %brief.id,
            issue_number,
            target_repo = %slug,
            reason_kind,
            "objective-rejection-record: recorded",
        );
    }
}

/// Reset the consecutive objective rejection run best-effort when the brief
/// carrying the `issue_number` provenance join key is accepted at intake
/// (`INV-mission-rejection-feedback`, `specs/concepts/mission.md`).
///
/// DELs `agentry:mission:{slug}:objective:{issue_number}:rejections` so
/// the consecutive count restarts from zero — acceptance proves the frame
/// moved past the prior rejections. A DEL failure is logged and never
/// propagated.
///
/// No-op when the brief does not carry both a parseable
/// `payload.target_repo` and a `payload.issue_number`.
///
/// `pub` for peer-test visibility (mirrors the `emit_brief_rejected` pattern).
/// Called by `brief_sequencer::process_next_brief` on the accept arm.
pub async fn reset_objective_rejection_run(conn: &mut ConnectionManager, brief: &Brief) {
    let Some(issue_number) = brief.payload.get("issue_number").and_then(|v| v.as_u64()) else {
        return;
    };
    let Some(target_repo) = brief.target_repo() else {
        return;
    };
    let slug = target_repo.slug();
    let key = objective_rejections_key(&slug, issue_number);
    if let Err(e) = conn.del::<_, ()>(&key).await {
        tracing::warn!(
            brief = %brief.id,
            issue_number,
            target_repo = %slug,
            error = %e,
            "objective-rejection-run-reset: DEL failed (best-effort)",
        );
    } else {
        tracing::debug!(
            brief = %brief.id,
            issue_number,
            target_repo = %slug,
            "objective-rejection-run-reset: run reset on acceptance",
        );
    }
}

/// Emit the brief-1b intake rejection signal: a `Failed` verdict on
/// `agentry:verdicts` plus a `BriefRejected` trace event on the brief's
/// trace stream. Best-effort — Redis hiccups are logged, never propagated
/// (the alternative is leaving the brief running through downstream
/// gates after we've already chosen to reject).
pub async fn emit_brief_rejected(
    conn: &mut ConnectionManager,
    brief: &Brief,
    err: &IntakeError,
    rejected_target_repo: Option<&TargetRepo>,
) {
    let reason_code = match err {
        IntakeError::MissingTargetRepo => "MissingTargetRepo",
        IntakeError::OwnerNotAllowed { .. } => "OwnerNotAllowed",
        IntakeError::TopologyMissingVerifier { .. } => "TopologyMissingVerifier",
        IntakeError::BudgetSizeWithExplicitSeconds => "BudgetSizeWithExplicitSeconds",
        IntakeError::BudgetSizeLMissingRationale => "BudgetSizeLMissingRationale",
    };
    let detail = format!("intake-reject: {err}");
    emit_intake_reject(conn, brief, reason_code, detail, rejected_target_repo).await;
}

/// Shared write-side of any intake-reject path. Atomically (best-effort)
/// publishes the triple every intake gate must emit so the orphan
/// detector and `cleanup_brief_at` cannot diverge between gates:
///
///   1. `Failed` verdict on `agentry:verdicts`,
///   2. `BriefRejected` trace event on the brief's per-brief trace stream,
///   3. terminal `BriefStateRecord` with
///      [`Reason::IntakeRejected { kind: reason_code }`] at
///      `agentry:brief:<id>:state`.
///
/// `reason_code` is the IntakeError-discriminant-shaped tag that lands in
/// both the trace payload and the terminal :state record (e.g.
/// `"MissingTargetRepo"`, `"OwnerNotAllowed"`, `"SubstrateAuthDown"`,
/// `"SubstrateProbeUnrunnable"`). Every new intake gate must call this helper
/// rather than open-coding the triple — see #625 close + the substrate-auth
/// probe added 2026-05.
pub(crate) async fn emit_intake_reject(
    conn: &mut ConnectionManager,
    brief: &Brief,
    reason_code: &str,
    detail: String,
    rejected_target_repo: Option<&TargetRepo>,
) {
    let verdict = Verdict::new(brief.id.clone(), VerdictKind::Failed).with_reason(detail.clone());
    if let Err(e) = redis_io::append_verdict(conn, &verdict).await {
        tracing::error!(
            brief = %brief.id,
            error = %e,
            "intake-reject: failed to append Failed verdict to verdicts stream",
        );
    }
    let target_repo_label = rejected_target_repo
        .map(TargetRepo::display_qualified)
        .unwrap_or_default();
    let payload = serde_json::json!({
        "kind": "BriefRejected",
        "reason": reason_code,
        "detail": detail,
        "target_repo": target_repo_label,
        "cohort_labels": brief.cohort_labels,
    });
    let event = orchestrator_types::Event::new(EventKind::Event { payload });
    let mut writer = RedisTraceWriter::new(conn.clone());
    if let Err(e) = writer.append(&brief.id, "daemon", &event).await {
        tracing::warn!(
            brief = %brief.id,
            error = %e,
            "intake-reject: failed to append BriefRejected trace event",
        );
    }
    let state_record = orchestrator_types::lifecycle::BriefStateRecord {
        brief_id: brief.id.clone(),
        state: orchestrator_types::lifecycle::BriefState::Failed {
            reason: orchestrator_types::lifecycle::Reason::IntakeRejected {
                kind: reason_code.to_string(),
            },
        },
        parent_brief_id: brief.parent_brief.clone(),
        composition_role: None,
        at: orchestrator_types::now(),
    };
    let state_key = brief.id.key_state();
    match serde_json::to_string(&state_record) {
        Ok(json) => {
            if let Err(e) = conn.set::<_, _, ()>(&state_key, json).await {
                tracing::error!(brief = %brief.id, error = %e, "intake-reject: failed to write terminal :state record");
            }
        }
        Err(e) => {
            tracing::error!(brief = %brief.id, error = %e, "intake-reject: failed to serialize BriefStateRecord")
        }
    }
    tracing::warn!(
        brief = %brief.id,
        reason = reason_code,
        target_repo = %target_repo_label,
        "intake-reject: brief rejected at pre-mint gate",
    );
    // INV-mission-rejection-feedback: record the rejection against the
    // objective best-effort. No-op for non-mission briefs (no issue_number).
    // Called after the primary reject triple so the record is the observer,
    // never the blocker.
    record_objective_rejection_best_effort(conn, brief, reason_code).await;
}

/// Wall-clock seconds for each [`BudgetSize`] variant.
/// ONE const table — all resolution goes through here; no second source.
const BUDGET_SIZE_S_SECONDS: u64 = 1200;
const BUDGET_SIZE_M_SECONDS: u64 = 2400;
const BUDGET_SIZE_L_SECONDS: u64 = 3600;

/// Resolve `brief.budget.size` to `brief.budget.max_wall_seconds` via the
/// const table above. Called after `validate_intake_full` returns `Accept`
/// so that every downstream consumer (reaper, permit broker, dashboard) only
/// ever reads `max_wall_seconds`, never `size`.
///
/// No-op when `budget.size` is `None` — the reaper's own
/// `DEFAULT_WALL_CLOCK_SECONDS` fallback applies unchanged, exactly as before
/// this field existed.
///
/// `pub` for peer-test visibility; the production call-site is
/// `brief_sequencer::process_next_brief` after gate acceptance.
pub fn resolve_budget_size(brief: &mut orchestrator_types::Brief) {
    let Some(size) = brief.budget.size.take() else {
        return;
    };
    // Rationale is consumed at resolution; downstream sees max_wall_seconds only.
    brief.budget.size_rationale = None;
    brief.budget.max_wall_seconds = Some(match size {
        BudgetSize::S => BUDGET_SIZE_S_SECONDS,
        BudgetSize::M => BUDGET_SIZE_M_SECONDS,
        BudgetSize::L => BUDGET_SIZE_L_SECONDS,
    });
}

pub(crate) fn count_keyspace_items(json_path: &Path) -> usize {
    let body = match std::fs::read_to_string(json_path) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let value: serde_json::Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(_) => return 0,
    };
    if let Some(nodes) = value.get("nodes").and_then(|n| n.as_array()) {
        return nodes.len();
    }
    if let Some(items) = value.get("items").and_then(|n| n.as_array()) {
        return items.len();
    }
    0
}
