use orchestrator_types::{review::Severity, ValidatorPipeline};
use std::collections::HashSet;
use validators::{ValidatorFinding, ValidatorReport};

fn names(pipeline: ValidatorPipeline) -> Vec<&'static str> {
    validators::registry_for(pipeline)
        .iter()
        .map(|v| v.name())
        .collect()
}

#[test]
fn test_mechanical_dispatch() {
    assert_eq!(
        names(ValidatorPipeline::Mechanical),
        vec!["fmt_check", "clippy_scoped", "arch_check"]
    );
}

#[test]
fn test_refactor_dispatch() {
    assert_eq!(
        names(ValidatorPipeline::Refactor),
        vec!["clippy_workspace", "test_workspace", "arch_check"]
    );
}

#[test]
fn test_bug_fix_dispatch() {
    assert_eq!(
        names(ValidatorPipeline::BugFix),
        vec!["test_workspace", "arch_check"]
    );
}

#[test]
fn test_feature_dispatch() {
    assert_eq!(
        names(ValidatorPipeline::Feature),
        vec!["test_workspace", "arch_check", "clippy_workspace"]
    );
}

#[test]
fn test_substrate_dispatch() {
    assert_eq!(
        names(ValidatorPipeline::Substrate),
        vec!["test_workspace", "arch_check", "clippy_workspace"]
    );
}

#[test]
fn test_triage_and_trivial_doc_dispatch_empty() {
    assert!(names(ValidatorPipeline::Triage).is_empty());
    assert!(names(ValidatorPipeline::TrivialDoc).is_empty());
}

fn all_kinds() -> Vec<ValidatorPipeline> {
    vec![
        ValidatorPipeline::Refactor,
        ValidatorPipeline::BugFix,
        ValidatorPipeline::Mechanical,
        ValidatorPipeline::Feature,
        ValidatorPipeline::Substrate,
        ValidatorPipeline::Triage,
        ValidatorPipeline::TrivialDoc,
    ]
}

#[test]
fn test_validator_names_are_unique_per_kind() {
    for k in all_kinds() {
        let ns = names(k);
        let set: HashSet<&&str> = ns.iter().collect();
        assert_eq!(
            set.len(),
            ns.len(),
            "duplicate validator name in pipeline for {k:?}: {ns:?}"
        );
    }
}

#[test]
fn with_message_pushes_blocker_finding() {
    let r = ValidatorReport::fail("dispatch", vec![]).with_message("boom".to_string());
    assert!(!r.passed);
    assert_eq!(r.findings.len(), 1);
    assert_eq!(r.findings[0].severity, Severity::Blocker);
    assert_eq!(r.findings[0].message, "boom");
}

#[test]
fn report_serializes_to_json_with_expected_fields() {
    let r = ValidatorReport::fail(
        "x",
        vec![ValidatorFinding {
            file: Some("a.rs".into()),
            line: Some(3),
            severity: Severity::Blocker,
            message: "m".into(),
        }],
    );
    let v = serde_json::to_value(&r).expect("serialize");
    assert_eq!(v["validator_name"], "x");
    assert_eq!(v["passed"], false);
    assert_eq!(v["findings"][0]["severity"], "blocker");
    assert_eq!(v["findings"][0]["message"], "m");
}
