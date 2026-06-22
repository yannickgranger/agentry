//! The Image hexagon (`RFC-unifying-iac` §4): produce the pinned image a member
//! references, never pinning one whose contents fail to link. See
//! `specs/concepts/image.md`.

/// The result of a build: either a pinned image reference, or a refusal because
/// the contents failed the link/smoke check — the invariant that a binary that
/// cannot link in the target is never installed. See
/// `specs/concepts/image.md ## ImageBuildOutcome`.
#[derive(Debug, PartialEq, Eq)]
pub enum ImageBuildOutcome {
    /// The image built and is pinned to an immutable digest reference.
    Pinned {
        /// The digest-pinned reference a member may declare.
        reference: String,
    },
    /// The contents failed the link/smoke check; nothing is pinned.
    SmokeFailed {
        /// What failed to link.
        detail: String,
    },
}

/// Why a build could not run to a verdict — distinct from a `SmokeFailed`
/// outcome, which is a valid result. See
/// `specs/concepts/image.md ## ImageBuildError`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ImageBuildError {
    /// The build backend could not be launched, or exited before a verdict.
    #[error("image build backend failed: {detail}")]
    Backend {
        /// What went wrong.
        detail: String,
    },
}

/// The image-build port (`RFC-unifying-iac` §4): build the image the builder is
/// configured for and yield an [`ImageBuildOutcome`] — a pinned reference or a
/// smoke refusal — or an [`ImageBuildError`] if the build could not run.
/// Object-safe (held as `&dyn ImageBuilder`); adapters live behind it. See
/// `specs/concepts/image.md ## ImageBuilder`.
pub trait ImageBuilder {
    /// Build the configured image into a pinned reference, or report why not.
    fn build(&self) -> Result<ImageBuildOutcome, ImageBuildError>;
}
