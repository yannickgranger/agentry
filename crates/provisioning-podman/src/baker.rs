//! The Image-layer bake's podman surface — [`PodmanBaker`], the local-podman
//! implementation of the engine's [`Baker`] port. Isolated here so the `"podman"`
//! build literal lives in one named file (mirroring `network_probe.rs` /
//! `image_probe.rs`); the `arch-ban-podman-outside-spawner` fence exempts this file
//! as part of the provisioning context's podman surface (RFC §3.2 / §5 / §7). The
//! post-bake smoke-fence and the produced-digest read are delegated to
//! [`PodmanImageProbe`](crate::PodmanImageProbe) (in `image_probe.rs`), so the only
//! podman process literal here is `podman build`. See
//! `specs/concepts/provisioning.md ## PodmanBaker`.

use std::path::Path;

use async_trait::async_trait;
use provisioning::{BakeOutcome, BakeStage, Baker, ImageDigestResult, ImageProbe, ToolSmokeResult};
use provisioning_model::{Digest, ImageManifest, PackageManager};
use tokio::fs;
use tokio::process::Command;

use crate::PodmanImageProbe;

/// The local-podman implementation of [`Baker`]: it generates a Containerfile from
/// the `ImageManifest`, runs `podman build` to produce the image tagged by the
/// manifest's `produces` name, then reuses [`PodmanImageProbe`](crate::PodmanImageProbe)
/// for the post-bake smoke-fence and the produced-digest read, minting a validated
/// `Digest`. Stateless — bake is not a hot path. See
/// `specs/concepts/provisioning.md ## PodmanBaker`.
#[derive(Clone, Copy, Debug, Default)]
pub struct PodmanBaker;

#[async_trait]
impl Baker for PodmanBaker {
    async fn bake(&self, manifest: &ImageManifest) -> BakeOutcome {
        let tag = manifest.produces.name();
        if let Err(detail) = run_build(tag, &containerfile_for(manifest)).await {
            return BakeOutcome::Failed {
                stage: BakeStage::Build,
                detail,
            };
        }
        if let Some(detail) = smoke_all(tag, &manifest.smoke_tools).await {
            return BakeOutcome::Failed {
                stage: BakeStage::Smoke,
                detail,
            };
        }
        match mint_digest(tag).await {
            Ok(digest) => BakeOutcome::Baked { digest },
            Err(detail) => BakeOutcome::Failed {
                stage: BakeStage::Mint,
                detail,
            },
        }
    }
}

/// Generate the Containerfile for `manifest`: a `FROM` the (optionally
/// digest-pinned) `base`, an install step via the package manager when `packages`
/// is non-empty, and a step per bootstrap command. When the manifest declares a
/// `builder` (RFC §5), the output is **multi-stage**: a `FROM <builder.image> AS
/// build` stage that copies the whole build context into `/ctx` and runs the
/// builder `steps` (which reference their source under `/ctx`), and after the
/// runtime stage's package/bootstrap steps each `builder.artifacts` path is
/// copied out of it (`COPY --from=build`). The build context is the host-cloned
/// tool source staged by [`run_build`]'s caller — no credential ever enters a
/// layer (RFC §5 / §6.1). An unset `builder` bakes single-stage,
/// byte-identical to the prior output. Pure — no I/O, so it is unit-testable
/// without podman.
#[must_use]
pub fn containerfile_for(manifest: &ImageManifest) -> String {
    let mut lines = Vec::new();
    if let Some(builder) = &manifest.builder {
        lines.push(format!("FROM {} AS build", builder.image));
        // The build context (host-cloned tool source) is the builder's input,
        // exposed at `/ctx`; the `steps` reference their crate under it. The
        // context carries source only — never a credential (RFC §5 / §6.1).
        lines.push("COPY . /ctx".to_string());
        for step in &builder.steps {
            lines.push(format!("RUN {step}"));
        }
    }
    lines.push(format!("FROM {}", manifest.base));
    if !manifest.packages.is_empty() {
        lines.push(format!(
            "RUN {}",
            install_command(manifest.package_manager, &manifest.packages)
        ));
    }
    for cmd in &manifest.bootstrap_commands {
        lines.push(format!("RUN {cmd}"));
    }
    if let Some(builder) = &manifest.builder {
        for artifact in &builder.artifacts {
            lines.push(format!("COPY --from=build {artifact} {artifact}"));
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// The package-install shell command for `manager` over `packages`.
fn install_command(manager: PackageManager, packages: &[String]) -> String {
    let joined = packages.join(" ");
    match manager {
        PackageManager::Apk => format!("apk add --no-cache {joined}"),
        PackageManager::Apt => format!("apt-get update && apt-get install -y {joined}"),
    }
}

/// Write `containerfile` into a fresh build-context dir and run `podman build`,
/// tagging the result `tag`. Returns `Err(detail)` on any failure. The context dir
/// is always removed afterward (the build proper is factored into [`build_in`] so
/// cleanup runs on every path). This is the file's only `podman` process literal.
async fn run_build(tag: &str, containerfile: &str) -> Result<(), String> {
    let build_dir = std::env::temp_dir().join(format!(
        "agentry-bake-{}-{}",
        sanitize(tag),
        std::process::id()
    ));
    fs::create_dir_all(&build_dir)
        .await
        .map_err(|e| format!("create build context {}: {e}", build_dir.display()))?;
    let result = build_in(tag, containerfile, &build_dir).await;
    let _ = fs::remove_dir_all(&build_dir).await;
    result
}

/// The build step proper: write the Containerfile into `build_dir` and run
/// `podman build`. Factored out of [`run_build`] so the context dir is cleaned up
/// whether the build succeeds or fails.
async fn build_in(tag: &str, containerfile: &str, build_dir: &Path) -> Result<(), String> {
    fs::write(build_dir.join("Containerfile"), containerfile)
        .await
        .map_err(|e| format!("write Containerfile: {e}"))?;
    let output = Command::new("podman")
        .args(["build", "-t", tag])
        .arg(build_dir)
        .output()
        .await
        .map_err(|e| format!("exec podman build: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(format!("podman build {tag} failed: {}", stderr.trim()))
}

/// Replace path-hostile characters in an image tag so it can name a temp dir.
fn sanitize(tag: &str) -> String {
    tag.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Run the post-bake smoke-fence over every `tool`, reusing `PodmanImageProbe`.
/// Returns `Some(detail)` for the first tool that does not link inside the built
/// image, else `None`.
async fn smoke_all(tag: &str, tools: &[String]) -> Option<String> {
    let probe = PodmanImageProbe;
    for tool in tools {
        match probe.smoke(tag, tool).await {
            ToolSmokeResult::Linked => {}
            ToolSmokeResult::Failed { detail } => {
                return Some(format!("{tool} does not link in {tag}: {detail}"));
            }
            ToolSmokeResult::Unreachable { detail } => {
                return Some(format!("{tag} could not be run to smoke {tool}: {detail}"));
            }
        }
    }
    None
}

/// Read the produced image's content digest via `PodmanImageProbe` and parse it
/// into a validated `Digest`. Returns `Err(detail)` if the image is absent, the
/// read failed, or the reported digest is malformed.
async fn mint_digest(tag: &str) -> Result<Digest, String> {
    match PodmanImageProbe.digest(tag).await {
        ImageDigestResult::Present { digest } => Digest::parse(&digest)
            .ok_or_else(|| format!("podman reported a malformed digest for {tag}: {digest}")),
        ImageDigestResult::Absent => Err(format!(
            "built image {tag} not found when reading its digest"
        )),
        ImageDigestResult::Unreadable { detail } => Err(detail),
    }
}

/// Bake every declared image-class through `baker`, in `images` order, collecting
/// one [`BakeOutcome`] per class. The returned vector is index-aligned with
/// `images` — the engine's `commit_digests` relies on that order to pin each
/// `Baked` digest back onto the right `produces`. Sequential (bake is not a hot
/// path, and a shared build host serialises `podman build` anyway).
pub async fn run_bake_all(baker: &dyn Baker, images: &[ImageManifest]) -> Vec<BakeOutcome> {
    let mut outcomes = Vec::with_capacity(images.len());
    for image in images {
        outcomes.push(baker.bake(image).await);
    }
    outcomes
}
