//! `HostLockProbe` flock behaviour against a real lock file in a temp dir. Pure
//! filesystem (no exec, no network), so it runs in plain CI — unlike the
//! exec-based U1 host probe. Stands in for a running daemon by holding an
//! exclusive `flock` on the lock file via a second file description, exactly the
//! contention the daemon's `InstanceLock` produces.

use fs2::FileExt;
use provisioning::{run_d1_lock, CheckOutcome, LockProbe, LockProbeResult};
use provisioning_podman::HostLockProbe;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

/// A unique temp dir for one test, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("agentry-d1-lock-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn dir(&self) -> &str {
        self.0.to_str().expect("utf-8 temp path")
    }

    fn lock_path(&self) -> PathBuf {
        self.0.join("orchestratord.lock")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn free_when_no_lock_file() {
    let dir = TempDir::new("free");

    assert_eq!(
        HostLockProbe.try_acquire(dir.dir()).await,
        LockProbeResult::Free
    );

    let check = run_d1_lock(&HostLockProbe, dir.dir()).await;
    assert_eq!(check.id, "D1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn held_when_locked_by_another_fd() {
    let dir = TempDir::new("held");

    // Stand in for a running daemon: hold an exclusive flock on the lock file
    // and stamp our PID, exactly as the daemon's InstanceLock does.
    let mut holder = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(dir.lock_path())
        .expect("open lock file");
    holder.try_lock_exclusive().expect("hold the lock");
    write!(holder, "{}", std::process::id()).expect("stamp pid");

    assert_eq!(
        HostLockProbe.try_acquire(dir.dir()).await,
        LockProbeResult::Held {
            holder: Some(std::process::id()),
        }
    );

    let check = run_d1_lock(&HostLockProbe, dir.dir()).await;
    assert_eq!(check.id, "D1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));

    // Releasing the holder makes the lock free again.
    drop(holder);
    assert_eq!(
        HostLockProbe.try_acquire(dir.dir()).await,
        LockProbeResult::Free
    );
}
