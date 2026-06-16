//! I2 in-image tool smoke-test against real podman (Gate-4 reality). `#[ignore]`
//! so the workspace `cargo test` compiles it but never runs it without podman.
//! The Linked / Failed cases are gated on `AGENTRY_TEST_SMOKE_IMAGE` +
//! `AGENTRY_TEST_SMOKE_TOOL` (env-injected, never hardcoded).
//!
//! Run with, e.g.:
//! `AGENTRY_TEST_SMOKE_IMAGE=docker.io/library/alpine:3.21 \
//!   AGENTRY_TEST_SMOKE_TOOL=apk \
//!   cargo test -p provisioning-podman --test image_smoke -- --ignored`

use provisioning::{ImageProbe, ToolSmokeResult};
use provisioning_podman::PodmanImageProbe;

fn smoke_image() -> Option<String> {
    std::env::var("AGENTRY_TEST_SMOKE_IMAGE").ok()
}

fn smoke_tool() -> Option<String> {
    std::env::var("AGENTRY_TEST_SMOKE_TOOL").ok()
}

/// The happy path: the declared tool runs inside the real image (`Linked`).
#[tokio::test]
#[ignore = "requires podman + a real image (AGENTRY_TEST_SMOKE_IMAGE / _TOOL)"]
async fn real_tool_links_in_real_image() {
    let (Some(image), Some(tool)) = (smoke_image(), smoke_tool()) else {
        return;
    };
    let observed = PodmanImageProbe.smoke(&image, &tool).await;
    assert_eq!(
        observed,
        ToolSmokeResult::Linked,
        "expected {tool} --version to link + run in {image}"
    );
}

/// A tool that is absent from the image runs nothing → `Failed` (not `Linked`).
#[tokio::test]
#[ignore = "requires podman + a real image (AGENTRY_TEST_SMOKE_IMAGE)"]
async fn absent_tool_fails_in_real_image() {
    let Some(image) = smoke_image() else { return };
    let observed = PodmanImageProbe
        .smoke(&image, "definitely-not-a-real-binary-xyz")
        .await;
    assert!(
        matches!(observed, ToolSmokeResult::Failed { .. }),
        "expected an absent tool to Fail, got {observed:?}"
    );
}

/// A bogus image cannot be run at all → `Unreachable` (distinct from a tool
/// that is present but cannot run). Needs only podman, no pullable image.
#[tokio::test]
#[ignore = "requires podman"]
async fn bogus_image_is_unreachable() {
    let observed = PodmanImageProbe
        .smoke("localhost/agentry-definitely-absent:none", "sh")
        .await;
    assert!(
        matches!(observed, ToolSmokeResult::Unreachable { .. }),
        "expected a bogus image to be Unreachable, got {observed:?}"
    );
}
