//! The host-side workspace-volume probe — the W1 check's I/O realisation. It
//! inspects a realised `GitClone` workspace by reading its git HEAD on the host
//! (`git -C <location> rev-parse HEAD`), reporting a `VolumePopulationResult`.

use async_trait::async_trait;
use provisioning::{VolumePopulationResult, VolumeProbe};
use tokio::process::Command;

/// The host-side implementation of [`VolumeProbe`]: it reads the git HEAD of a
/// realised workspace clone via `git -C <location> rev-parse HEAD`. A populated
/// clone reports `Populated { sha }` (the observed HEAD); a directory that is
/// empty, not a git repo, or has no commit reports `Unpopulated` (the boot
/// blocker — `git rev-parse HEAD` exits non-zero); a probe that cannot run at all
/// (git absent, exec error) reports `Unreadable`. Stateless.
///
/// The `GitClone` workspace is realised host-side as a bind-of-worktree before the
/// primary container starts, so the host reads its HEAD pre-launch — which is why
/// W1 catches an empty clone *before* the coder runs. The `location` is
/// composition-derived (the realised workspace path), never hardcoded.
///
/// See `specs/concepts/provisioning.md ## HostWorkspaceProbe`.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostWorkspaceProbe;

#[async_trait]
impl VolumeProbe for HostWorkspaceProbe {
    async fn population(&self, location: &str) -> VolumePopulationResult {
        match Command::new("git")
            .args(["-C", location, "rev-parse", "HEAD"])
            .output()
            .await
        {
            Ok(out) if out.status.success() => {
                let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if sha.is_empty() {
                    VolumePopulationResult::Unpopulated
                } else {
                    VolumePopulationResult::Populated { sha }
                }
            }
            // git ran and reported no HEAD: an empty dir, a non-git dir, or a repo
            // with no commit — all the boot blocker. (Distinct from `Err`, where
            // git could not be executed at all — a genuine probe failure.)
            Ok(_) => VolumePopulationResult::Unpopulated,
            Err(err) => VolumePopulationResult::Unreadable {
                detail: format!("could not run `git -C {location} rev-parse HEAD`: {err}"),
            },
        }
    }
}
