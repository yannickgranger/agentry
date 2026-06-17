//! The host-side D1 check: probe whether the daemon's single-instance lock is
//! acquirable. [`HostLockProbe`] opens the lock file the daemon flocks
//! (`<state_dir>/orchestratord.lock`) read-only and attempts a non-blocking
//! exclusive `flock`: a clean acquire (released at once) is `Free`; a would-block
//! is `Held` (a daemon is running — the #1866 double-daemon guard), naming the
//! holder PID the daemon stamps into the lock file when readable; an absent lock
//! is `Free`. The engine owns the rule (`run_d1_lock` /
//! `LockProbeResult::classify`); this adapter owns the flock I/O. See
//! `specs/concepts/provisioning.md ## HostLockProbe`.

use async_trait::async_trait;
use fs2::FileExt;
use provisioning::{LockProbe, LockProbeResult};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The lock file name the daemon flocks under its state directory. A conformist
/// data convention shared with `orchestration.md ## InstanceLock` (the daemon's
/// `LOCK_FILENAME`): the dependency-direction fence forbids importing the
/// daemon's guard, so the convention is re-declared here.
const LOCK_FILENAME: &str = "orchestratord.lock";

/// The host-side implementation of [`LockProbe`]: it opens
/// `<state_dir>/orchestratord.lock` read-only and tries a non-blocking exclusive
/// `flock`, releasing immediately on success. A clean acquire → `Free`; a
/// would-block → `Held` with the holder PID (read from the lock file, best
/// effort); an absent lock file → `Free`; any other I/O error → `Unreadable`.
/// Stateless and non-destructive — the read-only open never truncates the
/// daemon's stamped PID.
///
/// A member of `provisioning-podman`, it carries no daemon-crate dependency (the
/// dependency-direction fence) — only the `provisioning` engine, `fs2` (the same
/// `flock` wrapper the daemon's `InstanceLock` uses), and `std`.
///
/// See `specs/concepts/provisioning.md ## HostLockProbe`.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostLockProbe;

#[async_trait]
impl LockProbe for HostLockProbe {
    async fn try_acquire(&self, state_dir: &str) -> LockProbeResult {
        let lock_path = Path::new(state_dir).join(LOCK_FILENAME);
        let mut file = match File::open(&lock_path) {
            Ok(file) => file,
            // An absent lock file (or state dir) means no daemon ever locked here.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return LockProbeResult::Free;
            }
            Err(err) => {
                return LockProbeResult::Unreadable {
                    detail: format!("open {}: {err}", lock_path.display()),
                };
            }
        };
        match file.try_lock_exclusive() {
            // Acquired — drop the file at once (closing the fd releases the
            // flock), so the real daemon launch later is not blocked.
            Ok(()) => {
                drop(file);
                LockProbeResult::Free
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => LockProbeResult::Held {
                holder: read_pid(&mut file),
            },
            Err(err) => LockProbeResult::Unreadable {
                detail: format!("flock {}: {err}", lock_path.display()),
            },
        }
    }
}

/// Read the holder PID the daemon stamps into the lock file (best effort — an
/// unreadable or unparseable file yields `None`).
fn read_pid(file: &mut File) -> Option<u32> {
    let mut buf = String::new();
    file.read_to_string(&mut buf).ok()?;
    buf.trim().parse().ok()
}
