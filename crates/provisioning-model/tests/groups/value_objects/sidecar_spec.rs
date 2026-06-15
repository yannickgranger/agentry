//! Serde round-trip sanity for the `SidecarSpec` value object.
//! See specs/concepts/provisioning.md.

use provisioning_model::{ImageRef, SidecarSpec};

#[test]
fn round_trips() {
    let s = SidecarSpec {
        image: ImageRef::from("ra-query-sidecar"),
        mcp_port: 3000,
        mcp_path: "/mcp".to_string(),
    };
    let json = serde_json::to_string(&s).expect("serialize");
    let back: SidecarSpec = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, s);
}
