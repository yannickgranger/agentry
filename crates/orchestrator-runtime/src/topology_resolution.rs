//! Resolving the topology a CLI-authored brief dispatches with.
//!
//! `captain new-brief` may omit `--topology`; when it does, the brief inherits
//! its project's `default_topology` (RFC-provisioning-bounded-context Phase 3 —
//! "WIRE `default_topology`"). Wiring a non-`None` `brief.project` is what
//! activates the per-project machinery the rest of Phase 3 builds — the
//! topology-apply hold (`brief_sequencer::park_if_topology_held`) and the
//! per-project intake permit both no-op while `brief.project` is `None`.
//!
//! The choice is pure over the registered team catalog (`list_teams`), so it is
//! unit-testable without Redis; the command handler performs the
//! `fetch_project` + `list_teams` I/O and feeds this resolver. An unversioned
//! `default_topology` (`TeamName`) resolves to its **highest registered
//! version** in the catalog — the default tracks the latest registered revision
//! of the named topology.

use orchestrator_types::{TeamName, VersionedRef};

/// The outcome of choosing a brief's dispatch topology — a rich signal rather
/// than a bare `Option`, mirroring the `dispatch_preflight::DispatchPreflight`
/// idiom so the caller renders a precise operator-facing message per arm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedTopology {
    /// The dispatchable ref: an explicit `--topology`, or the project's
    /// `default_topology` resolved to its highest registered version.
    Resolved(VersionedRef),
    /// No explicit `--topology` and the project declares no `default_topology`
    /// — the author must pass `--topology` (or `--project` whose default is set).
    NoDefault,
    /// The project's `default_topology` names a team absent from the catalog —
    /// the topology must be registered (seeded) before a brief can default to it.
    DefaultUnregistered(TeamName),
}

/// Choose the topology a brief dispatches with. An explicit ref (CLI
/// `--topology`) is used verbatim. Otherwise the project's `default_topology`
/// (a [`TeamName`]) is resolved to its highest registered version present in
/// `catalog` — the `(name, version)` pairs from `list_teams`.
#[must_use]
pub fn resolve_dispatch_topology(
    explicit: Option<VersionedRef>,
    default_topology: Option<&TeamName>,
    catalog: &[(TeamName, u32)],
) -> ResolvedTopology {
    if let Some(explicit) = explicit {
        return ResolvedTopology::Resolved(explicit);
    }
    let Some(name) = default_topology else {
        return ResolvedTopology::NoDefault;
    };
    let highest = catalog
        .iter()
        .filter(|(catalog_name, _)| catalog_name == name)
        .map(|(_, version)| *version)
        .max();
    match highest {
        Some(version) => ResolvedTopology::Resolved(VersionedRef::new(name.0.clone(), version)),
        None => ResolvedTopology::DefaultUnregistered(name.clone()),
    }
}
