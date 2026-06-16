//! Serde round-trip sanity for the `ImageManifest` value object.
//! See specs/concepts/provisioning.md ## ImageManifest.

use provisioning_model::{ImageManifest, ImageRef, PackageManager};

#[test]
fn round_trips_a_baked_image_class() {
    let m = ImageManifest {
        base: ImageRef::from("debian:bookworm-slim"),
        package_manager: PackageManager::Apt,
        packages: vec!["ca-certificates".to_string(), "git".to_string()],
        bootstrap_commands: vec!["update-ca-certificates".to_string()],
        produces: ImageRef::from("agentry-agent"),
        smoke_tools: vec!["git".to_string(), "rg".to_string()],
    };
    let json = serde_json::to_string(&m).expect("serialize");
    let back: ImageManifest = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, m);
    assert_eq!(back.package_manager, PackageManager::Apt);
    assert_eq!(back.packages.len(), 2);
    assert_eq!(back.bootstrap_commands.len(), 1);
    assert_eq!(back.produces.name(), "agentry-agent");
    assert!(back.produces.digest().is_none());
    assert_eq!(back.smoke_tools, vec!["git".to_string(), "rg".to_string()]);
}
