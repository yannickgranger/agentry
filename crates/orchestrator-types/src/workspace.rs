use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Live handle to a brief's host workspace. Held by the daemon across the
/// brief's roles; bind-mounted into each role that declares it.
///
/// The kernel owns only the materialized *data* (the brief id + the two host
/// paths) so the provisioning adapter can hold a `BriefWorkspace` without
/// depending on the runtime crate (RFC-provisioning §11 P3). The allocation
/// logic — the process-wide workspace-root static and its `root`/`init`/
/// `reset_for_test` accessors, plus `for_brief`/`allocate`/the bare-clone +
/// git-worktree machinery — lives in `orchestrator-runtime`'s `workspace`
/// module.
#[derive(Debug, Clone)]
pub struct BriefWorkspace {
    pub brief_id: crate::BriefId,
    pub host_path: PathBuf,
    /// Per-brief recon scratch dir — a sibling of `host_path`, bound `:rw`
    /// into BOTH coder passes at container path `/recon`. The recon pass
    /// emits its `ReconDecision` here; the write pass reads it. Same host
    /// dir across the two passes, so it survives between recon and write.
    /// Torn down with the workspace only at brief terminal (TearDown
    /// disposition); preserved on non-ship for forensics, mirroring
    /// `host_path`. Deterministically re-derivable from the brief id.
    pub scratch_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceRef {
    Local(PathBuf),
    Remote {
        repo_url: String,
        branch_ref: String,
    },
}

impl WorkspaceRef {
    pub fn local(path: impl Into<PathBuf>) -> Self {
        Self::Local(path.into())
    }

    pub fn remote(repo_url: impl Into<String>, branch_ref: impl Into<String>) -> Self {
        Self::Remote {
            repo_url: repo_url.into(),
            branch_ref: branch_ref.into(),
        }
    }
}
