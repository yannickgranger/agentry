//! The image verify checks' podman surface — isolated here so the `"podman"`
//! process literal lives in one named, documented file (mirroring
//! `network_probe.rs`). The `arch-ban-podman-outside-spawner` fence exempts this
//! file as part of the provisioning context's podman surface
//! (RFC-provisioning-bounded-context.md §3.2 / §7). [`PodmanImageProbe`] reads a
//! built image's content digest (I1); [`run_i1_images`] runs I1 across the
//! declared image-classes. The engine owns the per-image rule
//! (`run_i1` / `ImageDigestResult::evaluate`); this adapter owns the I/O and the
//! per-class iteration. See `specs/concepts/provisioning.md ## PodmanImageProbe`.

use async_trait::async_trait;
use provisioning::{CheckOutcome, ImageDigestResult, ImageProbe, ProvisionCheck, ProvisionVerdict};
use provisioning_model::ImageManifest;
use tokio::process::Command;

/// The local-podman implementation of [`ImageProbe`]: `digest` runs
/// `podman image inspect --format '{{.Digest}}' <image>` and maps the read — a
/// content digest → `Present`; a "no such image" non-zero exit → `Absent`; any
/// other non-zero exit or an empty digest → `Unreadable`. Stateless — verify is
/// not a hot path. See `specs/concepts/provisioning.md ## PodmanImageProbe`.
#[derive(Clone, Copy, Debug, Default)]
pub struct PodmanImageProbe;

#[async_trait]
impl ImageProbe for PodmanImageProbe {
    async fn digest(&self, image: &str) -> ImageDigestResult {
        let output = match Command::new("podman")
            .args(["image", "inspect", "--format", "{{.Digest}}", image])
            .output()
            .await
        {
            Ok(output) => output,
            Err(err) => {
                return ImageDigestResult::Unreadable {
                    detail: format!("exec podman image inspect {image}: {err}"),
                };
            }
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            // `podman image inspect` exits non-zero with "image not known" / "no
            // such image" when the name is absent locally — the common,
            // non-failure case. Any other non-zero exit is a genuine read error.
            if stderr.contains("not known") || stderr.contains("no such image") {
                return ImageDigestResult::Absent;
            }
            return ImageDigestResult::Unreadable {
                detail: format!("podman image inspect {image} failed: {}", stderr.trim()),
            };
        }
        let digest = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if digest.is_empty() {
            return ImageDigestResult::Unreadable {
                detail: format!("podman image inspect {image} returned no digest"),
            };
        }
        ImageDigestResult::Present { digest }
    }
}

/// Run I1 across `images`, one check per declared image-class, into a
/// `ProvisionVerdict`. Each check is labelled `I1:{produced-name}`.
///
/// For a class whose `produces` pins a digest, the produced image is inspected via
/// `probe` and its digest compared against the pin (`evaluate`). A class still
/// **digest-absent** (not yet baked) is `Degraded`, not `Fail` — there is no pin
/// to check against yet, which is not a failure of the running image.
pub async fn run_i1_images(probe: &dyn ImageProbe, images: &[ImageManifest]) -> ProvisionVerdict {
    let mut checks = Vec::with_capacity(images.len());
    for image in images {
        let id = format!("I1:{}", image.produces.name());
        let outcome = match image.produces.digest() {
            Some(pinned) => probe
                .digest(image.produces.name())
                .await
                .evaluate(&pinned.to_string()),
            None => CheckOutcome::Degraded {
                reason: format!(
                    "{} is not yet baked (no pinned digest)",
                    image.produces.name()
                ),
            },
        };
        checks.push(ProvisionCheck { id, outcome });
    }
    ProvisionVerdict { checks }
}
