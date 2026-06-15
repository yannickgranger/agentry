//! Serde round-trip sanity for the `CheckOutcome` enum.
//! See specs/concepts/provisioning.md.

use provisioning::CheckOutcome;

#[test]
fn all_variants_round_trip() {
    for o in [
        CheckOutcome::Pass,
        CheckOutcome::Fail {
            expected: "alive".to_string(),
            actual: "dead".to_string(),
        },
        CheckOutcome::Degraded {
            reason: "NOAUTH".to_string(),
        },
    ] {
        let json = serde_json::to_string(&o).expect("serialize");
        let back: CheckOutcome = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, o);
    }
}
