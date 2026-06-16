//! The I2 check runner — smoke-test a tool inside a built image via an
//! [`ImageProbe`] and label the verdict `I2`. This is the glibc smoke-fence
//! (RFC §5): a binary that cannot link in its target image is never installed.

use crate::{ImageProbe, ProvisionCheck};

/// Run the I2 check for `tool` inside the image named `image` via `probe`: execute
/// `tool --version` inside the image, classify the observation, and label it `I2`.
/// The whole rule lives in the engine so it is one place, exercised by every
/// `ImageProbe` implementation.
pub async fn run_i2(probe: &dyn ImageProbe, image: &str, tool: &str) -> ProvisionCheck {
    let observed = probe.smoke(image, tool).await;
    ProvisionCheck {
        id: "I2".to_string(),
        outcome: observed.classify(),
    }
}
