//! `run_bake_all`: bakes every declared image-class through a `Baker`, in order.
//! Exercised with a fake `Baker` (NO real podman) to prove the index-alignment the
//! engine's `commit_digests` relies on — the i-th outcome is the i-th image-class.
//! See specs/concepts/provisioning.md ## PodmanBaker.

use async_trait::async_trait;
use provisioning::{BakeOutcome, BakeStage, Baker};
use provisioning_model::{Digest, ImageManifest, ImageRef, PackageManager};
use provisioning_podman::run_bake_all;

/// A fake `Baker` keyed on the produced name: an `ok-` class bakes, anything else
/// fails — and the `Failed` detail carries the name, so the assertions can prove the
/// i-th outcome came from the i-th image-class.
struct NameBaker;

#[async_trait]
impl Baker for NameBaker {
    async fn bake(&self, manifest: &ImageManifest) -> BakeOutcome {
        let name = manifest.produces.name();
        if name.starts_with("ok-") {
            BakeOutcome::Baked {
                digest: Digest::parse(&format!("sha256:{}", "b".repeat(64))).expect("valid digest"),
            }
        } else {
            BakeOutcome::Failed {
                stage: BakeStage::Build,
                detail: name.to_string(),
            }
        }
    }
}

fn image(produces: &str) -> ImageManifest {
    ImageManifest {
        base: ImageRef::from("debian:trixie-slim"),
        package_manager: PackageManager::Apt,
        packages: vec![],
        bootstrap_commands: vec![],
        produces: ImageRef::from(produces),
        smoke_tools: vec![],
        builder: None,
    }
}

#[tokio::test]
async fn bakes_each_class_in_order() {
    let images = vec![image("ok-agent"), image("bad-toolchain"), image("ok-extra")];
    let outcomes = run_bake_all(&NameBaker, &images).await;

    assert_eq!(outcomes.len(), 3);
    assert!(matches!(outcomes[0], BakeOutcome::Baked { .. }));
    // The middle outcome is the middle image-class — index alignment holds.
    assert!(
        matches!(&outcomes[1], BakeOutcome::Failed { detail, .. } if detail == "bad-toolchain"),
        "{:?}",
        outcomes[1]
    );
    assert!(matches!(outcomes[2], BakeOutcome::Baked { .. }));
}

#[tokio::test]
async fn an_empty_image_set_bakes_nothing() {
    let outcomes = run_bake_all(&NameBaker, &[]).await;
    assert!(outcomes.is_empty());
}
