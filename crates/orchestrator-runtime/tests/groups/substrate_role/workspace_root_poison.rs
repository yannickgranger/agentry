//! Asserts the `unwrap_or_else(|poison| poison.into_inner())` recovery
//! pattern on the `WORKSPACE_ROOT` static `RwLock<Option<PathBuf>>` in
//! `crate::workspace`: a prior panic that poisons the lock must NOT
//! cascade into a panic on subsequent calls to `BriefWorkspace::init`,
//! `BriefWorkspace::root`, or `BriefWorkspace::reset_for_test` — all
//! three are on paths the daemon and CLI exercise at boot / every brief.
//!
//! Mirrors `workspace_bare_clone_poison.rs` in shape. The test reaches the
//! private static via `__workspace_root_for_test` (see `workspace.rs`);
//! inline `#[cfg(test)] mod tests` in src/ is banned by
//! `arch-ban-inline-cfg-test-in-src`.

use orchestrator_runtime::workspace::__workspace_root_for_test;
use std::panic;
use std::path::PathBuf;
use std::thread;

#[test]
fn workspace_root_lock_recovers_from_poison() {
    let handle = thread::spawn(|| {
        let _ = panic::catch_unwind(panic::AssertUnwindSafe(|| {
            // Lock is clean at this point; into_inner is an unreachable fallback.
            let _g = match __workspace_root_for_test().write() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            panic!("intentional panic to poison the WORKSPACE_ROOT lock");
        }));
    });
    assert!(
        handle.join().is_ok(),
        "poison thread did not join — test setup broken"
    );

    assert!(
        __workspace_root_for_test().is_poisoned(),
        "WORKSPACE_ROOT should be poisoned after the panicking thread joined"
    );

    // All three public callers of WORKSPACE_ROOT must survive the poisoned lock.
    orchestrator_runtime::workspace::init(PathBuf::from("/tmp/agentry-workspace-root-poison-test"));
    let _ = orchestrator_runtime::workspace::root();
    orchestrator_runtime::workspace::reset_for_test();
}
