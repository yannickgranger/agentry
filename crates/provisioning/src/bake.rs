//! The engine's "commit the minted digest to the manifest" rule (RFC §4 / §5) —
//! the model side of a bake, kept pure and out of the I/O path. `provisioning-podman`
//! bakes (`run_bake_all`) and the composition root persists the manifest; this owns
//! only the transformation of a bake run's outcomes into the declared image set.

use provisioning_model::ImageManifest;

use crate::BakeOutcome;

/// Apply the minted digests from a bake run back onto the declared image-classes —
/// the engine's "commit the minted digest to the manifest" rule (RFC §4 / §5). For
/// each `Baked { digest }` outcome, the image-class at the same index has its
/// `produces` pinned to that digest; a `Failed` outcome leaves its class untouched
/// (its produced image is not re-pinned). `outcomes` MUST be in `images` order — the
/// bake-all adapter (`provisioning-podman`'s `run_bake_all`) guarantees this; any
/// length mismatch simply pins the overlapping prefix. Returns the number of classes
/// pinned, so the caller can skip persisting an unchanged manifest. Pure — no I/O;
/// the file write is the composition root's.
pub fn commit_digests(images: &mut [ImageManifest], outcomes: &[BakeOutcome]) -> usize {
    let mut pinned = 0;
    for (image, outcome) in images.iter_mut().zip(outcomes) {
        if let BakeOutcome::Baked { digest } = outcome {
            image.produces = image.produces.clone().with_digest(digest.clone());
            pinned += 1;
        }
    }
    pinned
}
