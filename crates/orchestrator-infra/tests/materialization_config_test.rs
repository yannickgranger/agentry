//! Exercises [`MaterializationConfig::resolve_cache_root`]: the `Some`
//! override branch, the `None` work-root fallback, and the invariant that
//! the fallback is never one of the eliminated compile-time literals.

use orchestrator_infra::config::MaterializationConfig;
use std::path::{Path, PathBuf};

#[test]
fn explicit_cache_root_wins_over_work_root() {
    let cfg = MaterializationConfig {
        cache_root: Some(PathBuf::from("/srv/materialization-cache")),
    };
    let resolved = cfg.resolve_cache_root(Path::new("/some/other/work/root"));
    assert_eq!(resolved, PathBuf::from("/srv/materialization-cache"));
}

#[test]
fn unset_cache_root_falls_back_to_work_root_segment() {
    let cfg = MaterializationConfig { cache_root: None };
    let resolved = cfg.resolve_cache_root(Path::new("/work/root"));
    assert_eq!(resolved, PathBuf::from("/work/root/materialization"));
}

#[test]
fn fallback_is_not_an_eliminated_literal() {
    let cfg = MaterializationConfig { cache_root: None };
    let resolved = cfg.resolve_cache_root(Path::new("/work/root"));
    assert_ne!(resolved, PathBuf::from("/var/lib/agentry/cfdb"));
    assert_ne!(resolved, PathBuf::from("/tmp/agentry-cfdb-db-local"));
}
