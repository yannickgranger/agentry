use std::path::{Path, PathBuf};

use provisioning_model::VolumeSource;
use serde::{Deserialize, Serialize};

/// The git identity of a repo-backed brief workspace — the `target_repo`, the
/// `branch` it tracks, and the exact `sha` the clone was checked out at. The
/// materialized facts of a `git clone`, captured by the runtime allocator once
/// at clone time so the daemon composition root can declare the workspace as a
/// portable [`VolumeSource::GitClone`] without re-resolving the repo.
///
/// A value object: immutable, equality-by-value. It is the **declared** form of
/// the workspace (what a cluster backend would clone natively), distinct from
/// the **realised** host path the podman backend binds. Absent for a scratch
/// (probe-role) workspace that names no repo. See
/// `specs/concepts/brief_workspace.md ## GitWorkspace`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorkspace {
    /// The repository the workspace is cloned from (the forge URL).
    pub target_repo: String,
    /// The branch the workspace tracks (the brief's base branch).
    pub branch: String,
    /// The commit the clone was checked out at (the worktree HEAD).
    pub sha: String,
}

/// Live handle to a brief's host workspace. Held by the daemon across the
/// brief's roles; bind-mounted into each role that declares it.
///
/// The kernel owns only the materialized *data* (the brief id, the two host
/// paths, and — for a repo-backed clone — its [`GitWorkspace`] git identity) so
/// the provisioning adapter can hold a `BriefWorkspace` without depending on the
/// runtime crate (RFC-provisioning §11 P3). The allocation logic — the
/// process-wide workspace-root static and its `root`/`init`/`reset_for_test`
/// accessors, plus `for_brief`/`allocate`/the bare-clone + git-worktree
/// machinery — lives in `orchestrator-runtime`'s `workspace` module.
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
    /// The git identity of the clone, when this is a repo-backed workspace —
    /// the facts the composition root declares as a [`VolumeSource::GitClone`].
    /// `None` for a scratch (probe-role) workspace, and for the deterministic
    /// path-only reconstruction ([`for_brief_in`](Self::for_brief_in)) the
    /// backend uses to re-derive the realised mount: the declared source
    /// travels separately as dispatch intent (`RoleSpec.workspace_source`),
    /// never re-resolved off disk.
    pub git: Option<GitWorkspace>,
}

impl BriefWorkspace {
    /// Derive the deterministic `BriefWorkspace` for `brief_id` under `root`
    /// WITHOUT touching the filesystem or running git: the single source of
    /// truth for the `<root>/briefs/<brief_id>` host path and its
    /// `<root>/briefs/<brief_id>.recon` scratch sibling.
    ///
    /// Lives with the kernel type (not `orchestrator-runtime`'s allocation
    /// module) so the provisioning/podman adapter can reconstruct a brief's
    /// workspace from the daemon composition root's workspace root + the brief
    /// id, with no back-dependency on the runtime crate
    /// (RFC-provisioning §11 back-dep inversion). Use the runtime
    /// `workspace::allocate`/`allocate_at` to actually create it on disk.
    #[must_use]
    pub fn for_brief_in(root: &Path, brief_id: &crate::BriefId) -> Self {
        let briefs = root.join("briefs");
        Self {
            brief_id: brief_id.clone(),
            host_path: briefs.join(&brief_id.0),
            scratch_path: briefs.join(format!("{}.recon", brief_id.0)),
            // Path-only reconstruction — the git identity is not re-derived off
            // disk; it rides `RoleSpec.workspace_source` as declared intent.
            git: None,
        }
    }

    /// The **declared** workspace [`VolumeSource`] this workspace realizes — the
    /// portable form the daemon composition root hands to `render` and a backend
    /// realizes natively. A repo-backed clone declares a [`VolumeSource::GitClone`]
    /// (`target_repo`/`sha`/`branch` — a cluster backend clones it directly, no
    /// host path leaked); a scratch (probe-role) workspace with no [`git`](Self::git)
    /// identity declares a [`VolumeSource::HostBind`], podman-local by nature.
    ///
    /// Resolved once at the composition root off the allocator's result, never off
    /// the path-only reconstruction (whose `git` is always `None`).
    #[must_use]
    pub fn declared_source(&self) -> VolumeSource {
        match &self.git {
            Some(g) => VolumeSource::GitClone {
                target_repo: g.target_repo.clone(),
                sha: g.sha.clone(),
                branch: g.branch.clone(),
            },
            None => VolumeSource::HostBind {
                host_path: self.host_path.display().to_string(),
            },
        }
    }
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
