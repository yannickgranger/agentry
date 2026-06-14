//! Behaviour of the `ImageRef` value object — in particular the load-bearing
//! wire-compatibility round-trip (digest-absent ImageRef ⟷ bare JSON string).
//! See specs/concepts/provisioning.md ## ImageRef.

use provisioning_model::ImageRef;

/// A well-formed sha256 digest: 64 lowercase hex characters.
const VALID_HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn from_str_name_only_has_no_digest() {
    let r = ImageRef::from("alpine:3.21");
    assert_eq!(r.name(), "alpine:3.21");
    assert!(r.digest().is_none());
}

#[test]
fn from_string_name_only_has_no_digest() {
    let r = ImageRef::from(String::from("alpine:3.21"));
    assert_eq!(r.name(), "alpine:3.21");
    assert!(r.digest().is_none());
}

#[test]
fn from_str_with_digest_tail_pins_digest() {
    let raw = format!("img@sha256:{VALID_HEX}");
    let r = ImageRef::from(raw.as_str());
    assert_eq!(r.name(), "img");
    let d = r.digest().expect("digest must be pinned");
    assert_eq!(d.algorithm(), "sha256");
    assert_eq!(d.hex(), VALID_HEX);
}

#[test]
fn malformed_at_tail_folds_into_name() {
    // A `@`-tail that is not a valid digest is part of the name; never rejected.
    let raw = "img@not-a-digest";
    let r = ImageRef::from(raw);
    assert_eq!(r.name(), "img@not-a-digest");
    assert!(r.digest().is_none());
}

#[test]
fn display_name_only_renders_bare_name() {
    let r = ImageRef::from("alpine:3.21");
    assert_eq!(format!("{r}"), "alpine:3.21");
}

#[test]
fn display_with_digest_renders_oci_form() {
    let raw = format!("img@sha256:{VALID_HEX}");
    let r = ImageRef::from(raw.as_str());
    assert_eq!(format!("{r}"), raw);
}

/// THE load-bearing wire-compatibility round-trip (behaviour-neutrality of P1b).
///
/// A bare JSON string deserialises to a digest-absent ImageRef, and that
/// ImageRef serialises *back* to the **same bare JSON string** — never a JSON
/// object. This is the proof that `seed/roles/*.json` and persisted role records
/// keep `image` as a plain string across a save→load cycle.
#[test]
fn bare_string_round_trips_to_bare_string() {
    let original_json = "\"alpine:3.21\"";

    // Deserialise the bare JSON string → digest-absent ImageRef.
    let r: ImageRef = serde_json::from_str(original_json).expect("deserialize bare string");
    assert!(r.digest().is_none(), "bare string must yield no digest");
    assert_eq!(r.name(), "alpine:3.21");

    // Serialise back → MUST be the bare string, byte-identical to the original,
    // NOT a JSON object.
    let reserialised = serde_json::to_string(&r).expect("serialize");
    assert_eq!(reserialised, original_json);
}

#[test]
fn digest_present_image_ref_round_trips() {
    // name@sha256:<hex> survives serialise → deserialise → equal.
    let wire = format!("\"img@sha256:{VALID_HEX}\"");
    let r: ImageRef = serde_json::from_str(&wire).expect("deserialize");
    assert!(r.digest().is_some());

    let reserialised = serde_json::to_string(&r).expect("serialize");
    assert_eq!(reserialised, wire);

    let back: ImageRef = serde_json::from_str(&reserialised).expect("re-deserialize");
    assert_eq!(back, r);
}
