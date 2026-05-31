use agentry_role_runtime::precommit_gate::check_god_fn;
use std::path::PathBuf;

#[test]
#[ignore = "Slice B #954 implements check_god_fn; this test asserts behavior — un-ignore there"]
fn god_fn_rule_emits_finding_for_deliberate_god_fn() {
    let fixture_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/god_fn_fixture.rs");
    let findings = check_god_fn(&fixture_path);
    assert_eq!(
        findings.len(),
        1,
        "expected one finding for the deliberate god fn"
    );
    assert_eq!(findings[0].category, "complexity");
}

#[test]
#[ignore = "Slice B #954 implements check_god_fn; this test asserts behavior — un-ignore there"]
fn god_fn_rule_passes_clean_fn() {
    let clean_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
    let findings = check_god_fn(&clean_path);
    assert!(findings.is_empty(), "clean code should produce no findings");
}

#[test]
#[ignore = "Slice B #954 implements check_god_fn; this test asserts behavior — un-ignore there"]
fn god_fn_rule_emits_warn_not_blocker() {
    use orchestrator_types::Severity;
    let fixture_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/god_fn_fixture.rs");
    let findings = check_god_fn(&fixture_path);
    assert!(findings
        .iter()
        .all(|f| matches!(f.severity, Severity::Warn)));
}
