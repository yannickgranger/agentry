//! Pre-flight checks for `captain dispatch`.
//!
//! Two probes that run at the dispatching captain CLI BEFORE the brief
//! reaches the daemon — closing two silent-failure classes that the
//! daemon-side gates do not surface back to the operator:
//!
//! 1. **Team registry probe** ([`verify_topology_registered`], issue #1188).
//!    The daemon's `handle_brief → fetch_team` `tracing::error!`'s + `return`s
//!    when the topology key is absent, discarding the brief without a
//!    `state_log` entry.
//!
//! 2. **Role precondition probe** ([`verify_brief_preconditions`], issue
//!    #1192). The daemon's `partition_by_precondition` silently routes
//!    precondition-failing roles into the `skipped` set and synthesises
//!    `RoleDone(Shipped) — precondition unsatisfied, spawn elided`,
//!    flagging the brief as shipped even when the operator forgot a
//!    mandatory `payload` field (e.g. `acceptance_criteria` for the
//!    cheap-tier ac-verifier fan-out per `CLAUDE.md ## Brief discipline
//!    ### Intake fences`).

use orchestrator_infra::{redis_io, Error};
use orchestrator_types::role::RoleName;
use orchestrator_types::{Brief, RolePrecondition, TeamTopology, VersionedRef};
use redis::aio::ConnectionManager;

/// Result of [`verify_topology_registered`].
///
/// The `MissingTopology` variant carries the registered versions for the
/// queried topology name so that dispatch-side surfaces print an
/// actionable error rather than "topology not registered" alone.
#[derive(Debug, PartialEq, Eq)]
pub enum DispatchPreflight {
    /// The exact `(name, version)` is present in the team registry.
    Ok,
    /// The team key was absent. `available` is the SCAN-enumerated set of
    /// registered version suffixes (e.g. `["v1"]`) for the same name.
    /// Empty when no team is registered under that name at all.
    MissingTopology {
        name: String,
        version: u32,
        available: Vec<String>,
    },
    /// The probe failed with a non-NotFound error (Redis returned an error
    /// or the team JSON failed to deserialize). The dispatcher MAY proceed
    /// — `orchestrator submit` hits the same Redis and will surface the
    /// underlying failure there.
    Inconclusive(String),
}

/// Probe Redis for the brief's topology and enumerate registered
/// versions on miss. Read-only.
pub async fn verify_topology_registered(
    conn: &mut ConnectionManager,
    topology: &VersionedRef,
) -> DispatchPreflight {
    match redis_io::fetch_team(conn, topology).await {
        Ok(_) => DispatchPreflight::Ok,
        // `fetch_team` is the only call here that can emit `NotFound`,
        // so a NotFound is necessarily a team-key miss. Matching on the
        // variant alone (not on the `kind` literal) keeps the arm
        // refactor-safe if the `Error::NotFound { kind }` discriminant
        // ever changes its literal.
        Err(Error::NotFound { .. }) => {
            let available = enumerate_versions(conn, &topology.name).await;
            DispatchPreflight::MissingTopology {
                name: topology.name.clone(),
                version: topology.version,
                available,
            }
        }
        Err(e) => DispatchPreflight::Inconclusive(e.to_string()),
    }
}

/// SCAN `agentry:team:<name>:v*` and return the numerically-sorted,
/// deduplicated version suffixes (`v1`, `v2`, … `v10`). SCAN errors
/// degrade to an empty list — the caller still surfaces the miss, just
/// without a diagnostic enumeration. Sort is on the parsed `u32`
/// suffix so `v10` follows `v9`, not `v1` (lexicographic order would
/// misorder once any registry reaches v10).
async fn enumerate_versions(conn: &mut ConnectionManager, name: &str) -> Vec<String> {
    let prefix = format!("agentry:team:{name}:");
    let pattern = format!("{prefix}v*");
    let keys = match redis_io::scan_match(conn, &pattern, 100).await {
        Ok(k) => k,
        Err(_) => return Vec::new(),
    };
    let mut numeric: Vec<u32> = keys
        .into_iter()
        .filter_map(|k| k.strip_prefix(&prefix).and_then(parse_version_suffix))
        .collect();
    numeric.sort_unstable();
    numeric.dedup();
    numeric.into_iter().map(|n| format!("v{n}")).collect()
}

/// Parse the version suffix from a Redis team key — `v<u32>`. Returns
/// `None` for non-numeric suffixes so SCAN's `v*` pattern can include
/// (and we then ignore) any future non-numeric debris that lands under
/// the same prefix.
fn parse_version_suffix(s: &str) -> Option<u32> {
    s.strip_prefix('v').and_then(|n| n.parse().ok())
}

/// One topology-required precondition the dispatched brief does not
/// satisfy. The dispatching captain surfaces these on stderr so the
/// operator sees which role required which payload field — actionable
/// triage instead of "verdict=Shipped, why did nothing actually run?".
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct UnsatisfiedRolePrecondition {
    /// Role that declared the precondition (e.g.
    /// `ac-verifier-claude-agentry`).
    pub role: String,
    /// JSON-pointer the role's `RolePrecondition::RequiresBundlePath`
    /// expected to resolve against `brief.payload`
    /// (e.g. `/acceptance_criteria`).
    pub pointer: String,
}

/// Result of [`verify_brief_preconditions`].
///
/// `UnsatisfiedPreconditions` is non-empty by construction — empty list
/// is the `Ok` variant. `Inconclusive` covers Redis read failures while
/// fetching the team's role records; the dispatcher MAY proceed
/// (`orchestrator submit` will hit the same Redis), mirroring the
/// `DispatchPreflight::Inconclusive` policy.
#[derive(Debug, PartialEq, Eq)]
pub enum PreconditionPreflight {
    /// Every topology role's precondition (if any) is satisfied by
    /// `brief.payload`. Includes the no-precondition case.
    Ok,
    /// At least one role's `RequiresBundlePath` pointer resolves to
    /// absent / null / empty in `brief.payload`. The daemon would
    /// silently elide-ship each of these roles via
    /// `partition_by_precondition`; the operator would see verdict
    /// Shipped without the roles having actually run.
    UnsatisfiedPreconditions(Vec<UnsatisfiedRolePrecondition>),
    /// A non-NotFound infra error during role fetch. Caller logs +
    /// proceeds.
    Inconclusive(String),
}

/// Probe every topology role for an unsatisfied `RolePrecondition`
/// against `brief.payload`. Closes the silent-elide class documented in
/// issue #1192: the daemon's `partition_by_precondition`
/// (`daemon.rs:1219`) routes precondition-failing roles into the
/// `skipped` set and `synthesize_precondition_skip` emits
/// `RoleDone(Shipped)`. Operators see the brief verdict `shipped` and
/// learn nothing about the missing field.
///
/// Reuses the daemon's `precondition_runnable` semantics
/// (`crate::daemon::precondition_runnable`) by inlining the same truth
/// table via `RolePrecondition::is_satisfied` — same predicate, evaluated
/// at the dispatching captain BEFORE submit instead of at the daemon
/// AFTER ready-set computation. A role whose Redis fetch fails is
/// skipped (fail-open, mirroring `partition_by_precondition`'s
/// fail-open policy); the dispatcher logs a warning. Read-only.
pub async fn verify_brief_preconditions(
    conn: &mut ConnectionManager,
    team: &TeamTopology,
    brief: &Brief,
) -> PreconditionPreflight {
    let mut unsatisfied: Vec<UnsatisfiedRolePrecondition> = Vec::new();
    for role_ref in &team.roles {
        let role_name = RoleName(role_ref.name.0.clone());
        let role = match redis_io::fetch_role(conn, &role_name, role_ref.version).await {
            Ok(r) => r,
            Err(Error::NotFound { .. }) => {
                // Fail-open: the topology references a role that isn't
                // registered. The team_validator at
                // `daemon.rs::setup_brief` will surface this as a
                // structured `team_validation_failed` event — don't
                // double-report it as a precondition violation here.
                continue;
            }
            Err(e) => {
                // Non-NotFound infra error short-circuits the probe to
                // Inconclusive — same policy as the topology preflight.
                return PreconditionPreflight::Inconclusive(e.to_string());
            }
        };
        if let Some(precondition) = role.precondition.as_ref() {
            if !precondition.is_satisfied(&brief.payload) {
                let pointer = match precondition {
                    RolePrecondition::RequiresBundlePath { ptr } => ptr.clone(),
                };
                unsatisfied.push(UnsatisfiedRolePrecondition {
                    role: role_ref.name.0.clone(),
                    pointer,
                });
            }
        }
    }
    if unsatisfied.is_empty() {
        PreconditionPreflight::Ok
    } else {
        PreconditionPreflight::UnsatisfiedPreconditions(unsatisfied)
    }
}
