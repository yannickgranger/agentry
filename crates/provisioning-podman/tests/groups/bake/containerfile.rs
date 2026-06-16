//! Hermetic tests of `containerfile_for` — the pure Containerfile generation, no
//! podman and no I/O. The bake rule (FROM the base, install step, bootstrap steps)
//! is testable without a container runtime. Per docs/conventions/test_separation.md.

use provisioning_model::{ImageManifest, ImageRef, PackageManager};
use provisioning_podman::containerfile_for;

fn manifest(
    base: &str,
    pm: PackageManager,
    packages: &[&str],
    bootstrap: &[&str],
) -> ImageManifest {
    ImageManifest {
        base: ImageRef::from(base),
        package_manager: pm,
        packages: packages.iter().map(|p| (*p).to_string()).collect(),
        bootstrap_commands: bootstrap.iter().map(|c| (*c).to_string()).collect(),
        produces: ImageRef::from("agentry-test:bake"),
        smoke_tools: vec![],
    }
}

#[test]
fn apt_manifest_generates_from_install_and_bootstrap() {
    let cf = containerfile_for(&manifest(
        "debian:trixie-slim",
        PackageManager::Apt,
        &["git", "ripgrep"],
        &["echo hi"],
    ));
    assert!(cf.starts_with("FROM debian:trixie-slim\n"), "{cf}");
    assert!(
        cf.contains("RUN apt-get update && apt-get install -y git ripgrep\n"),
        "{cf}"
    );
    assert!(cf.contains("RUN echo hi\n"), "{cf}");
}

#[test]
fn apk_manifest_uses_apk_add() {
    let cf = containerfile_for(&manifest(
        "alpine:3.21",
        PackageManager::Apk,
        &["ripgrep"],
        &[],
    ));
    assert!(cf.contains("RUN apk add --no-cache ripgrep\n"), "{cf}");
}

#[test]
fn empty_packages_emits_no_install_step() {
    let cf = containerfile_for(&manifest("alpine:3.21", PackageManager::Apk, &[], &[]));
    assert_eq!(cf, "FROM alpine:3.21\n", "{cf}");
    assert!(!cf.contains("apk add"), "{cf}");
}

#[test]
fn a_digest_pinned_base_is_carried_into_from() {
    // A pinned base (OCI `name@algorithm:hex`) is carried verbatim into `FROM`, so
    // the bake builds from exactly the pinned build (RFC §5 "hardened later via
    // digest swap").
    let pinned = format!("alpine@sha256:{}", "a".repeat(64));
    let cf = containerfile_for(&manifest(&pinned, PackageManager::Apk, &[], &[]));
    assert_eq!(cf, format!("FROM {pinned}\n"), "{cf}");
}
