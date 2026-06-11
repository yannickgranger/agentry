//! Instance exclusivity guard — INV-orchestration-single-daemon-instance.
//!
//! Acquired in the composition root BEFORE the daemon's first side effect.
//! The OS-level flock is tied to process lifetime: the kernel releases it
//! when every fd referencing the open file description is closed, which
//! happens on graceful exit and on crash alike.

use fs2::FileExt;
use orchestrator_infra::Error;
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const LOCK_FILENAME: &str = "orchestratord.lock";
const RETRY_INTERVAL: Duration = Duration::from_millis(500);

/// RAII guard realizing `INV-orchestration-single-daemon-instance`.
///
/// Holds an OS exclusive advisory lock (flock) on the daemon lock file for
/// the lifetime of the value. The lock is released when the `InstanceLock`
/// drops — or when the process exits by any path (crash-safe).
#[must_use]
pub struct InstanceLock {
    _file: std::fs::File,
}

impl InstanceLock {
    /// Acquire the exclusive instance lock in `state_dir`.
    ///
    /// Retries for up to `max_wait_secs` to tolerate a just-signalled
    /// predecessor that has not yet released its lock (the `just redeploy`
    /// graceful handoff window). After the window expires, returns
    /// `Err(Error::Config(...))` naming the holder's PID (best-effort).
    ///
    /// Returns `Err(Error::Config(...))` when `state_dir` does not exist or
    /// is inaccessible (environmental failure, not lock contention).
    /// Returns `Err(Error::Io(...))` on unexpected I/O errors.
    pub async fn acquire(state_dir: &Path, max_wait_secs: u64) -> orchestrator_infra::Result<Self> {
        let lock_path = state_dir.join(LOCK_FILENAME);
        let deadline = Instant::now() + Duration::from_secs(max_wait_secs);

        loop {
            let mut file = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .open(&lock_path)
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::NotFound {
                        Error::Config(format!(
                            "state directory does not exist or is inaccessible \
                             ({}): {e}",
                            state_dir.display()
                        ))
                    } else {
                        Error::Io(e)
                    }
                })?;

            match file.try_lock_exclusive() {
                Ok(()) => {
                    // Write our PID so a contender can name the holder.
                    let pid = std::process::id();
                    let _ = file.seek(SeekFrom::Start(0));
                    let _ = file.set_len(0);
                    let _ = write!(file, "{pid}");
                    tracing::info!(
                        pid,
                        lock = %lock_path.display(),
                        "instance lock acquired"
                    );
                    return Ok(InstanceLock { _file: file });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    let holder = read_pid(&mut file);
                    if Instant::now() >= deadline {
                        let holder_desc = match holder {
                            Some(pid) => format!("PID {pid}"),
                            None => "unknown holder (lock file unreadable)".into(),
                        };
                        return Err(Error::Config(format!(
                            "orchestratord instance lock held by {holder_desc}; \
                             is another daemon running? (lock: {})",
                            lock_path.display()
                        )));
                    }
                    if let Some(pid) = holder {
                        tracing::debug!(
                            holder_pid = pid,
                            lock = %lock_path.display(),
                            "instance lock held; retrying"
                        );
                    } else {
                        tracing::debug!(
                            lock = %lock_path.display(),
                            "instance lock held by unknown process; retrying"
                        );
                    }
                    tokio::time::sleep(RETRY_INTERVAL).await;
                }
                Err(e) => return Err(Error::Io(e)),
            }
        }
    }
}

fn read_pid(file: &mut std::fs::File) -> Option<u32> {
    let mut buf = String::new();
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_to_string(&mut buf).ok()?;
    buf.trim().parse().ok()
}
