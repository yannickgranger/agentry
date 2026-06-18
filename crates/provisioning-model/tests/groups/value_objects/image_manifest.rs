//! Serde round-trip sanity for the `ImageManifest` value object.
//! See specs/concepts/provisioning.md ## ImageManifest.

use provisioning_model::{BuilderRecipe, ImageManifest, ImageRef, PackageManager};

#[test]
fn round_trips_a_baked_image_class() {
    let m = ImageManifest {
        base: ImageRef::from("debian:bookworm-slim"),
        package_manager: PackageManager::Apt,
        packages: vec!["ca-certificates".to_string(), "git".to_string()],
        bootstrap_commands: vec!["update-ca-certificates".to_string()],
        produces: ImageRef::from("agentry-agent"),
        smoke_tools: vec!["git".to_string(), "rg".to_string()],
        builder: None,
    };
    let json = serde_json::to_string(&m).expect("serialize");
    // A single-stage class omits `builder` from its JSON entirely (skip_serializing).
    assert!(!json.contains("builder"), "{json}");
    let back: ImageManifest = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, m);
    assert_eq!(back.package_manager, PackageManager::Apt);
    assert_eq!(back.packages.len(), 2);
    assert_eq!(back.bootstrap_commands.len(), 1);
    assert_eq!(back.produces.name(), "agentry-agent");
    assert!(back.produces.digest().is_none());
    assert_eq!(back.smoke_tools, vec!["git".to_string(), "rg".to_string()]);
    assert!(back.builder.is_none());
}

#[test]
fn round_trips_a_multi_stage_class_with_a_builder() {
    let m = ImageManifest {
        base: ImageRef::from("debian:trixie-slim"),
        package_manager: PackageManager::Apt,
        packages: vec!["git".to_string()],
        bootstrap_commands: vec![],
        produces: ImageRef::from("agentry-agent"),
        smoke_tools: vec!["cfdb".to_string()],
        builder: Some(BuilderRecipe {
            image: ImageRef::from("rust:1.96"),
            steps: vec!["cargo install --git https://oauth2:${GITEA_TOKEN}@agency.lab:3000/yg/cfdb.git --rev abc123 --root /usr/local --locked cfdb".to_string()],
            artifacts: vec!["/usr/local/bin/cfdb".to_string()],
        }),
    };
    let json = serde_json::to_string(&m).expect("serialize");
    let back: ImageManifest = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, m);
    let builder = back.builder.expect("builder present");
    assert_eq!(builder.image.name(), "rust:1.96");
    assert_eq!(builder.steps.len(), 1);
    assert_eq!(builder.artifacts, vec!["/usr/local/bin/cfdb".to_string()]);
}
