//! `commit_digests`: the engine's rule for applying a bake run's minted digests
//! back onto the declared image-classes (RFC §4 / §5). Pure — no podman, no I/O — so
//! the "pin the produced image to the minted digest, leave a failed class alone"
//! rule is testable in isolation. See specs/concepts/provisioning.md ## Baker.

use provisioning::{commit_digests, BakeOutcome, BakeStage};
use provisioning_model::{Digest, ImageManifest, ImageRef, PackageManager};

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

fn digest(fill: &str) -> Digest {
    Digest::parse(&format!("sha256:{}", fill.repeat(64))).expect("valid digest")
}

#[test]
fn a_baked_outcome_pins_its_class_produces_and_a_failed_one_is_left_alone() {
    let mut images = vec![image("agentry-agent"), image("agentry-toolchain")];
    let minted = digest("a");
    let outcomes = vec![
        BakeOutcome::Baked {
            digest: minted.clone(),
        },
        BakeOutcome::Failed {
            stage: BakeStage::Build,
            detail: "boom".to_string(),
        },
    ];

    let pinned = commit_digests(&mut images, &outcomes);

    assert_eq!(pinned, 1, "only the one Baked class is pinned");
    // The baked class keeps its name and is now pinned to the minted digest.
    assert_eq!(images[0].produces.name(), "agentry-agent");
    assert_eq!(images[0].produces.digest(), Some(&minted));
    // The failed class is untouched — still digest-absent.
    assert_eq!(images[1].produces.name(), "agentry-toolchain");
    assert_eq!(images[1].produces.digest(), None);
}

#[test]
fn no_baked_outcomes_pins_nothing() {
    let mut images = vec![image("agentry-agent")];
    let outcomes = vec![BakeOutcome::Failed {
        stage: BakeStage::Smoke,
        detail: "glibc".to_string(),
    }];

    assert_eq!(commit_digests(&mut images, &outcomes), 0);
    assert_eq!(images[0].produces.digest(), None);
}
