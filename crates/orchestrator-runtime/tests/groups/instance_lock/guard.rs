//! Regression coverage for InstanceLock guard behaviors.
//!
//! Covers:
//! - crash-safe-release: drop releases the OS flock so a successor can acquire
//! - already-held-abort: contending acquisition returns a Config error naming the holder
//! - missing-state-dir: environmental failure produces a Config error, not a generic Io error
//!
//! The already-held test relies on Linux flock(2) per-open-file-description
//! (OFD) semantics: two independent open() calls create distinct OFDs, and
//! flock(LOCK_EX | LOCK_NB) on the second OFD returns EWOULDBLOCK while the
//! first holds LOCK_EX. This is the kernel behavior documented in flock(2):
//! "An attempt to lock the file using one of these file descriptors may be
//! denied by a lock that the calling process has already placed via another
//! file descriptor."

use orchestrator_infra::Error;
use orchestrator_runtime::instance_lock::InstanceLock;
use tempfile::TempDir;

/// Dropping the lock releases the OS-level exclusive claim so a successor acquires it.
///
/// Simulates crash-safe release: when the process exits by any path, the OS
/// closes all file descriptors, releasing the flock. The subsequent acquire
/// from the successor daemon must succeed without waiting.
#[tokio::test]
async fn drop_releases_lock_for_successor() {
    let dir = TempDir::new().expect("tempdir");
    let lock = InstanceLock::acquire(dir.path(), 0)
        .await
        .expect("initial acquire must succeed");
    drop(lock); // OS flock released: File dropped → fd closed → flock freed
    let _ = InstanceLock::acquire(dir.path(), 0)
        .await
        .expect("successor acquire must succeed after drop");
}

/// A contending acquire (max_wait_secs=0) returns Error::Config naming the holder.
///
/// Uses two independent open() calls to the same file to create two distinct
/// open file descriptions. flock(2) enforces exclusive access per OFD, so the
/// second try_lock_exclusive() returns EWOULDBLOCK even within the same process.
#[tokio::test]
async fn already_held_aborts_with_config_error() {
    let dir = TempDir::new().expect("tempdir");
    let _first = InstanceLock::acquire(dir.path(), 0)
        .await
        .expect("first acquire must succeed");
    let err = InstanceLock::acquire(dir.path(), 0)
        .await
        .expect_err("second acquire must fail while first is held");
    match err {
        Error::Config(msg) => {
            assert!(
                msg.contains("instance lock held by"),
                "error should identify the holder; got: {msg}"
            );
        }
        other => panic!("expected Config error, got: {other:?}"),
    }
}

/// A missing state directory returns Error::Config, not a generic Io error.
///
/// Environmental failure (wrong config) is distinguished from lock contention
/// so the operator sees a clear directive rather than a raw I/O error.
#[tokio::test]
async fn missing_state_dir_is_config_error() {
    let dir = TempDir::new().expect("tempdir");
    let absent = dir.path().join("nonexistent");
    let err = InstanceLock::acquire(&absent, 0)
        .await
        .expect_err("must fail when state dir does not exist");
    match err {
        Error::Config(msg) => {
            assert!(
                msg.contains("does not exist"),
                "error should mention missing directory; got: {msg}"
            );
        }
        other => panic!("expected Config error for missing dir, got: {other:?}"),
    }
}
