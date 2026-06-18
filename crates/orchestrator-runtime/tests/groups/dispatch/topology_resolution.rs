//! Unit tests for [`orchestrator_runtime::topology_resolution`]
//! (RFC-provisioning-bounded-context Phase 3 — "WIRE `default_topology`").
//!
//! Pure over the injected `(name, version)` catalog — no Redis, so these are
//! plain `#[test]`s that run in the workspace-wide `cargo test` pass.

use orchestrator_runtime::topology_resolution::{resolve_dispatch_topology, ResolvedTopology};
use orchestrator_types::{TeamName, VersionedRef};

fn catalog(pairs: &[(&str, u32)]) -> Vec<(TeamName, u32)> {
    pairs
        .iter()
        .map(|(name, version)| (TeamName((*name).to_string()), *version))
        .collect()
}

/// An explicit ref is used verbatim and never consults the catalog or default.
#[test]
fn explicit_topology_wins() {
    let explicit = VersionedRef::new("agentry-bugfix-v0", 3);
    let default = TeamName("other-topology".to_string());
    let got = resolve_dispatch_topology(Some(explicit.clone()), Some(&default), &[]);
    assert_eq!(got, ResolvedTopology::Resolved(explicit));
}

/// With no explicit ref, the project default resolves to its HIGHEST registered
/// version present in the catalog — not the first, not the lowest.
#[test]
fn default_resolves_to_highest_registered_version() {
    let default = TeamName("agentry-self-host-v0".to_string());
    let cat = catalog(&[
        ("agentry-self-host-v0", 1),
        ("agentry-self-host-v0", 3),
        ("agentry-self-host-v0", 2),
        ("unrelated", 9),
    ]);
    let got = resolve_dispatch_topology(None, Some(&default), &cat);
    assert_eq!(
        got,
        ResolvedTopology::Resolved(VersionedRef::new("agentry-self-host-v0", 3))
    );
}

/// A single registered version resolves to exactly that version.
#[test]
fn default_resolves_single_version() {
    let default = TeamName("agentry-bugfix-v0".to_string());
    let cat = catalog(&[("agentry-bugfix-v0", 1)]);
    let got = resolve_dispatch_topology(None, Some(&default), &cat);
    assert_eq!(
        got,
        ResolvedTopology::Resolved(VersionedRef::new("agentry-bugfix-v0", 1))
    );
}

/// No explicit ref and no project default → `NoDefault`.
#[test]
fn no_explicit_and_no_default_is_no_default() {
    let got = resolve_dispatch_topology(None, None, &catalog(&[("anything", 1)]));
    assert_eq!(got, ResolvedTopology::NoDefault);
}

/// The default names a team absent from the catalog → `DefaultUnregistered`,
/// carrying the offending name (so the handler can name it in the error).
#[test]
fn default_absent_from_catalog_is_unregistered() {
    let default = TeamName("never-seeded".to_string());
    let cat = catalog(&[("agentry-self-host-v0", 1)]);
    let got = resolve_dispatch_topology(None, Some(&default), &cat);
    assert_eq!(
        got,
        ResolvedTopology::DefaultUnregistered(TeamName("never-seeded".to_string()))
    );
}

/// A name match is exact: a different team that shares a prefix does not
/// satisfy the default, and an empty catalog yields `DefaultUnregistered`.
#[test]
fn default_unregistered_when_only_other_names_present() {
    let default = TeamName("agentry-self-host-v0".to_string());
    let cat = catalog(&[("agentry-self-host-v0-extra", 5), ("other", 2)]);
    let got = resolve_dispatch_topology(None, Some(&default), &cat);
    assert_eq!(
        got,
        ResolvedTopology::DefaultUnregistered(TeamName("agentry-self-host-v0".to_string()))
    );
}
