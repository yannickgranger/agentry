//! `PodmanBaker::bake` against real podman (Gate-4 reality). `#[ignore]` so the
//! workspace `cargo test` compiles them but never runs them without podman. The
//! success path is env-gated on `AGENTRY_TEST_BAKE_BASE` + `AGENTRY_TEST_BAKE_TOOL`
//! (env-injected, never hardcoded); the build-failure path needs only podman.
//!
//! Run with, e.g. (a local base keeps it network-independent):
//! `AGENTRY_TEST_BAKE_BASE=docker.io/library/alpine:3.21 \
//!   AGENTRY_TEST_BAKE_TOOL=apk \
//!   cargo test -p provisioning-podman --test bake -- --ignored`

use provisioning::{BakeOutcome, BakeStage, Baker};
use provisioning_model::{ImageManifest, ImageRef, PackageManager};
use provisioning_podman::PodmanBaker;

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

/// The happy path: a finished build from a (local) base with no package install,
/// the declared tool smokes clean inside it, and a content `Digest` is minted →
/// `Baked`. No package fetch, so it does not need outbound network.
#[tokio::test]
#[ignore = "requires podman + a local base image (AGENTRY_TEST_BAKE_BASE / _TOOL)"]
async fn bakes_a_real_image_and_mints_a_digest() {
    let (Some(base), Some(tool)) = (env("AGENTRY_TEST_BAKE_BASE"), env("AGENTRY_TEST_BAKE_TOOL"))
    else {
        return;
    };
    let manifest = ImageManifest {
        base: ImageRef::from(base),
        package_manager: PackageManager::Apk,
        packages: vec![],
        bootstrap_commands: vec![],
        produces: ImageRef::from("localhost/agentry-bake-live:test"),
        smoke_tools: vec![tool],
        builder: None,
    };
    let outcome = PodmanBaker.bake(&manifest).await;
    assert!(
        matches!(outcome, BakeOutcome::Baked { .. }),
        "expected Baked, got {outcome:?}"
    );
}

/// A bogus base cannot be pulled, so the build fails → `Failed { stage: Build }`.
/// Needs only podman (the build fails fast on the absent base).
#[tokio::test]
#[ignore = "requires podman"]
async fn bogus_base_fails_at_build_stage() {
    let manifest = ImageManifest {
        base: ImageRef::from("localhost/agentry-definitely-absent-base:none"),
        package_manager: PackageManager::Apk,
        packages: vec![],
        bootstrap_commands: vec![],
        produces: ImageRef::from("localhost/agentry-bake-bogus:test"),
        smoke_tools: vec![],
        builder: None,
    };
    let outcome = PodmanBaker.bake(&manifest).await;
    assert!(
        matches!(
            outcome,
            BakeOutcome::Failed {
                stage: BakeStage::Build,
                ..
            }
        ),
        "expected Failed at Build, got {outcome:?}"
    );
}
