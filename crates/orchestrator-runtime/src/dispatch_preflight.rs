//! Pre-flight team-registry check for `captain dispatch`.
//!
//! Catches the silent-skip class where the daemon's
//! `handle_brief → fetch_team` returns `NotFound` and discards the brief
//! without state_log emission (see issue #1188). Runs at the dispatching
//! captain CLI BEFORE the brief reaches the daemon, so the dispatching
//! operator gets a structured error naming the registered versions
//! instead of an empty `agentry:brief:<id>:state_log`.

use orchestrator_infra::{redis_io, Error};
use orchestrator_types::VersionedRef;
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
