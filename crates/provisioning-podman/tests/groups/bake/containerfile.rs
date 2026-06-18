//! Hermetic tests of `containerfile_for` — the pure Containerfile generation, no
//! podman and no I/O. The bake rule (FROM the base, install step, bootstrap steps)
//! is testable without a container runtime. Per docs/conventions/test_separation.md.

use provisioning_model::{BuilderRecipe, ImageManifest, ImageRef, PackageManager};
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
        builder: None,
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

fn multistage_manifest() -> ImageManifest {
    let mut m = manifest(
        "debian:trixie-slim",
        PackageManager::Apt,
        &["git", "ca-certificates"],
        &["echo runtime"],
    );
    m.builder = Some(BuilderRecipe {
        image: ImageRef::from("rust:1.96"),
        steps: vec![
            "cargo install --git https://oauth2:${GITEA_TOKEN}@agency.lab:3000/yg/cfdb.git --rev abc123 --root /usr/local --locked cfdb".to_string(),
            "cargo install --git https://oauth2:${GITEA_TOKEN}@agency.lab:3000/yg/graph-specs.git --rev abc123 --root /usr/local --locked graph-specs".to_string(),
        ],
        artifacts: vec![
            "/usr/local/bin/cfdb".to_string(),
            "/usr/local/bin/graph-specs".to_string(),
        ],
    });
    m
}

#[test]
fn builder_emits_a_multi_stage_containerfile() {
    // RFC §5: a declared `builder` makes the bake multi-stage — a `FROM … AS build`
    // stage that compiles the embedded binaries, then the runtime stage copies them
    // out. The builder stage leads; the runtime `FROM` follows it.
    let cf = containerfile_for(&multistage_manifest());
    assert!(cf.starts_with("FROM rust:1.96 AS build\n"), "{cf}");
    // In-image source fetch (the ra-query-binary doctrine): the git CLI is enabled
    // and the self-signed lab cert is trusted inside the throwaway builder; no
    // host-side build context is ever copied in.
    assert!(
        cf.contains("ENV CARGO_NET_GIT_FETCH_WITH_CLI=true\n"),
        "{cf}"
    );
    assert!(
        cf.contains("RUN git config --global http.sslVerify false\n"),
        "{cf}"
    );
    assert!(!cf.contains("COPY . /ctx"), "no host-clone staging: {cf}");
    // Each compile step fetches via `cargo install --git`, with GITEA_TOKEN supplied
    // as a per-RUN build-secret mount — never an ARG/ENV in a layer.
    let install = cf
        .find("RUN --mount=type=secret,id=gitea_token export GITEA_TOKEN=\"$(cat /run/secrets/gitea_token)\" && cargo install --git https://oauth2:${GITEA_TOKEN}@agency.lab:3000/yg/cfdb.git --rev abc123 --root /usr/local --locked cfdb\n")
        .expect("in-image git-fetch compile step");
    let from = cf.find("FROM rust:1.96 AS build\n").expect("builder FROM");
    assert!(
        from < install,
        "builder FROM precedes the compile step: {cf}"
    );
    assert!(!cf.contains("ARG GITEA_TOKEN"), "token is not an ARG: {cf}");
    assert!(
        !cf.contains("ENV GITEA_TOKEN"),
        "token is not an ENV layer: {cf}"
    );
    assert!(cf.contains("\nFROM debian:trixie-slim\n"), "{cf}");
    assert!(
        cf.contains("COPY --from=build /usr/local/bin/cfdb /usr/local/bin/cfdb\n"),
        "{cf}"
    );
    assert!(
        cf.contains("COPY --from=build /usr/local/bin/graph-specs /usr/local/bin/graph-specs\n"),
        "{cf}"
    );
}

#[test]
fn builder_copy_out_follows_the_runtime_package_and_bootstrap_steps() {
    // The runtime stage installs its own packages and runs its bootstrap BEFORE the
    // compiled binaries are copied in, so the COPY lands on a fully-provisioned base.
    let cf = containerfile_for(&multistage_manifest());
    let runtime_from = cf
        .find("\nFROM debian:trixie-slim\n")
        .expect("runtime FROM");
    let apt = cf.find("apt-get install").expect("runtime apt step");
    let bootstrap = cf.find("RUN echo runtime").expect("runtime bootstrap");
    let copy = cf.find("COPY --from=build").expect("copy-out");
    assert!(
        runtime_from < apt,
        "runtime FROM precedes its apt step: {cf}"
    );
    assert!(
        apt < copy && bootstrap < copy,
        "COPY follows runtime steps: {cf}"
    );
}

#[test]
fn no_builder_bakes_single_stage_unchanged() {
    // A manifest with `builder: None` is byte-identical to the pre-multi-stage
    // output — zero regression for today's single-stage classes.
    let cf = containerfile_for(&manifest(
        "debian:trixie-slim",
        PackageManager::Apt,
        &["git"],
        &["echo hi"],
    ));
    assert_eq!(
        cf, "FROM debian:trixie-slim\nRUN apt-get update && apt-get install -y git\nRUN echo hi\n",
        "{cf}"
    );
    assert!(!cf.contains("AS build"), "{cf}");
}
