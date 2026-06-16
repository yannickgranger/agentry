//! The I1 check runner — read a built image's content digest via an
//! [`ImageProbe`] and label the verdict `I1`, comparing the observed digest
//! against the manifest's pinned digest.

use crate::{ImageProbe, ProvisionCheck};

/// Run the I1 check against the image named `image` via `probe`: read its content
/// digest, evaluate it against the `pinned` digest (`algorithm:hex`), and label it
/// `I1`. The whole rule lives in the engine so it is one place, exercised by every
/// `ImageProbe` implementation.
pub async fn run_i1(probe: &dyn ImageProbe, image: &str, pinned: &str) -> ProvisionCheck {
    let observed = probe.digest(image).await;
    ProvisionCheck {
        id: "I1".to_string(),
        outcome: observed.evaluate(pinned),
    }
}
