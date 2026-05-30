use quality_fast::{certify_relocation, CfdbDiff, EnvelopeVerdict, RelocationManifest};

#[test]
fn refactor_envelope_classifies_relocation() {
    let manifest = RelocationManifest {
        fns: vec!["run".into()],
    };

    let clean_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/envelope/clean_relocation.json");
    let clean_src = std::fs::read_to_string(&clean_path).expect("read clean_relocation.json");
    let clean_diff: CfdbDiff =
        serde_json::from_str(&clean_src).expect("parse clean_relocation.json");
    assert_eq!(
        certify_relocation(&clean_diff, &manifest),
        EnvelopeVerdict::Clean
    );

    let lost_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/envelope/lost_fn.json");
    let lost_src = std::fs::read_to_string(&lost_path).expect("read lost_fn.json");
    let lost_diff: CfdbDiff = serde_json::from_str(&lost_src).expect("parse lost_fn.json");
    assert!(matches!(
        certify_relocation(&lost_diff, &manifest),
        EnvelopeVerdict::OutOfEnvelope(b) if !b.is_empty()
    ));
}
