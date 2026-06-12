use agentry_role_runtime::precommit_gate::collect_blocker_findings;
use agentry_role_runtime::prompt::build_rework_banner;

#[test]
fn premature_abstraction_blocker_routes_to_rework() {
    let bundle = serde_json::json!({
        "team_context": {
            "messages": [
                {
                    "payload": {
                        "findings": [
                            {
                                "severity": "blocker",
                                "category": "premature_abstraction",
                                "message": "premature FooFactoryTrait: single impl, no SOLID principle",
                                "prohibitions": [],
                                "requirements": ["inline FooFactoryTrait; reintroduce on a second impl"]
                            }
                        ]
                    }
                }
            ]
        }
    });

    let findings = collect_blocker_findings(&bundle);
    assert_eq!(findings.len(), 1);
    assert!(
        findings[0]
            .requirements
            .contains(&"inline FooFactoryTrait; reintroduce on a second impl".to_string()),
        "requirements should contain the inline instruction"
    );

    let banner = build_rework_banner(&findings, None);
    assert!(
        banner.contains("inline FooFactoryTrait"),
        "rework banner should contain the requirement text"
    );
}

#[test]
fn premature_abstraction_warn_is_not_routed() {
    let bundle = serde_json::json!({
        "team_context": {
            "messages": [
                {
                    "payload": {
                        "findings": [
                            {
                                "severity": "warn",
                                "category": "premature_abstraction",
                                "message": "premature FooFactoryTrait: single impl, no SOLID principle",
                                "prohibitions": [],
                                "requirements": ["inline FooFactoryTrait; reintroduce on a second impl"]
                            }
                        ]
                    }
                }
            ]
        }
    });

    let findings = collect_blocker_findings(&bundle);
    assert!(
        findings.is_empty(),
        "a warn-severity premature_abstraction finding must not route to coder rework"
    );
}
