//! Serde round-trip sanity for the `MeiliManifest` value object.
//! See specs/concepts/provisioning.md.

use provisioning_model::{ImageRef, MeiliManifest};

#[test]
fn round_trips_with_name_pinned_image() {
    let m = MeiliManifest {
        name: "agentry-meilisearch".to_string(),
        image: ImageRef::from("getmeili/meilisearch:v1.10"),
        host_port: 7700,
        container_port: 7700,
    };
    let json = serde_json::to_string(&m).expect("serialize");
    let back: MeiliManifest = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, m);
    assert!(back.image.digest().is_none());
}
