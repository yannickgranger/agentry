use std::path::PathBuf;

use serde::{Deserialize, Serialize};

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
