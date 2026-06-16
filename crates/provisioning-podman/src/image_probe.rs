//! The image verify checks' podman surface — isolated here so the `"podman"`
//! process literal lives in one named, documented file (mirroring
//! `network_probe.rs`). The `arch-ban-podman-outside-spawner` fence exempts this
//! file as part of the provisioning context's podman surface
//! (RFC-provisioning-bounded-context.md §3.2 / §7). [`PodmanImageProbe`] reads a
//! built image's content digest (I1) and smoke-tests a tool inside it (I2);
//! [`run_i1_images`] / [`run_i2_images`] run those checks across the declared
//! image-classes. The engine owns the per-image rules (`run_i1` /
//! `ImageDigestResult::evaluate`, `run_i2` / `ToolSmokeResult::classify`); this
//! adapter owns the I/O and the per-class iteration. See
//! `specs/concepts/provisioning.md ## PodmanImageProbe`.

use async_trait::async_trait;
use provisioning::{
    CheckOutcome, ImageDigestResult, ImageProbe, ProvisionCheck, ProvisionVerdict, ToolSmokeResult,
};
use provisioning_model::ImageManifest;
use tokio::process::Command;

/// The local-podman implementation of [`ImageProbe`]: `digest` runs
/// `podman image inspect --format '{{.Digest}}' <image>`; `smoke` runs
/// `podman run --rm <image> <tool> --version` (the glibc smoke-fence). Stateless —
/// verify is not a hot path. See `specs/concepts/provisioning.md ## PodmanImageProbe`.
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

    async fn smoke(&self, image: &str, tool: &str) -> ToolSmokeResult {
        let output = match Command::new("podman")
            .args(["run", "--rm", image, tool, "--version"])
            .output()
            .await
        {
            Ok(output) => output,
            Err(err) => {
                return ToolSmokeResult::Unreachable {
                    detail: format!("exec podman run {image} {tool} --version: {err}"),
                };
            }
        };
        if output.status.success() {
            return ToolSmokeResult::Linked;
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        // podman exits **125** when it cannot run the image itself (image absent /
        // unpullable, container could not be created) — `Unreachable`, distinct
        // from a tool that is present but cannot run (a missing tool exits 127, a
        // glibc-skewed binary errors in the dynamic linker) — `Failed`. The exit
        // code is the robust signal; podman's stderr phrasing for an absent image
        // varies ("no such image" vs "Trying to pull … pinging container
        // registry" when it falls through to a pull).
        if output.status.code() == Some(125) {
            return ToolSmokeResult::Unreachable {
                detail: format!("podman run {image}: {}", stderr.trim()),
            };
        }
        ToolSmokeResult::Failed {
            detail: format!("{tool} --version in {image} failed: {}", stderr.trim()),
        }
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

/// Run I2 across `images`, one check per declared `smoke_tools` entry of each
/// class, into a `ProvisionVerdict`. Each check is labelled
/// `I2:{produced-name}:{tool}`.
///
/// For each image-class, every tool in its `smoke_tools` is run as
/// `tool --version` *inside* the produced image via `probe` and classified — the
/// glibc smoke-fence (RFC §5). A class with no `smoke_tools` contributes no I2
/// checks.
pub async fn run_i2_images(probe: &dyn ImageProbe, images: &[ImageManifest]) -> ProvisionVerdict {
    let mut checks = Vec::new();
    for image in images {
        let name = image.produces.name();
        for tool in &image.smoke_tools {
            let id = format!("I2:{name}:{tool}");
            let outcome = probe.smoke(name, tool).await.classify();
            checks.push(ProvisionCheck { id, outcome });
        }
    }
    ProvisionVerdict { checks }
}
