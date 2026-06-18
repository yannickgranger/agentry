//! `render_bake` / `bake_exit_code`: the `provisioning bake` CLI's pure
//! report-rendering and exit-code mapping. No I/O, no podman — a `Failed` bake is
//! the hard gate (non-zero), an all-`Baked` (or empty) run is `0`. See
//! specs/concepts/provisioning.md ## Baker.

use provisioning::{BakeOutcome, BakeStage};
use provisioning_cli::{bake_exit_code, render_bake};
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

fn baked() -> BakeOutcome {
    BakeOutcome::Baked {
        digest: Digest::parse(&format!("sha256:{}", "c".repeat(64))).expect("valid digest"),
    }
}

fn failed() -> BakeOutcome {
    BakeOutcome::Failed {
        stage: BakeStage::Build,
        detail: "podman build failed".to_string(),
    }
}

#[test]
fn render_lists_each_class_with_its_outcome_and_a_summary() {
    let images = vec![image("agentry-agent"), image("agentry-toolchain")];
    let outcomes = vec![baked(), failed()];

    let report = render_bake(&images, &outcomes);

    assert!(report.contains("agentry-agent"), "{report}");
    assert!(report.contains("BAKED sha256:"), "{report}");
    assert!(report.contains("agentry-toolchain"), "{report}");
    assert!(report.contains("FAILED at Build"), "{report}");
    assert!(report.contains("1 baked, 1 failed"), "{report}");
}

#[test]
fn exit_code_is_nonzero_iff_any_class_failed() {
    assert_eq!(bake_exit_code(&[baked(), baked()]), 0);
    assert_eq!(bake_exit_code(&[baked(), failed()]), 1);
    assert_eq!(bake_exit_code(&[]), 0);
}
