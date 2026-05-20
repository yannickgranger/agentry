use orchestrator_types::kind::TaskShape;

#[test]
fn kind_serialization_kebab_case() {
    let cases = [
        (TaskShape::TrivialDoc, "\"trivial-doc\""),
        (TaskShape::TrivialMechanical, "\"trivial-mechanical\""),
        (TaskShape::Mechanical, "\"mechanical\""),
        (TaskShape::BugFix, "\"bug-fix\""),
        (TaskShape::Feature, "\"feature\""),
        (TaskShape::Migration, "\"migration\""),
        (TaskShape::Portage, "\"portage\""),
        (TaskShape::Sweep, "\"sweep\""),
        (TaskShape::Triage, "\"triage\""),
    ];
    for (variant, wire) in cases {
        let json = serde_json::to_string(&variant).expect("ser");
        assert_eq!(
            json, wire,
            "variant {variant:?} did not serialize to {wire}"
        );
    }
}

#[test]
fn kind_deserialization_roundtrip() {
    let cases = [
        ("\"trivial-doc\"", TaskShape::TrivialDoc),
        ("\"trivial-mechanical\"", TaskShape::TrivialMechanical),
        ("\"mechanical\"", TaskShape::Mechanical),
        ("\"bug-fix\"", TaskShape::BugFix),
        ("\"feature\"", TaskShape::Feature),
        ("\"migration\"", TaskShape::Migration),
        ("\"portage\"", TaskShape::Portage),
        ("\"sweep\"", TaskShape::Sweep),
        ("\"triage\"", TaskShape::Triage),
    ];
    for (wire, expected) in cases {
        let got: TaskShape = serde_json::from_str(wire).expect("de");
        assert_eq!(
            got, expected,
            "wire {wire} did not deserialize to {expected:?}"
        );
    }
}

#[test]
fn kind_rejects_unknown_string() {
    assert!(serde_json::from_str::<TaskShape>("\"made-up\"").is_err());
}

#[test]
fn kind_requires_contract_trivial() {
    assert!(!TaskShape::TrivialDoc.requires_contract());
    assert!(!TaskShape::TrivialMechanical.requires_contract());
}

#[test]
fn kind_requires_contract_non_trivial() {
    for v in [
        TaskShape::Mechanical,
        TaskShape::BugFix,
        TaskShape::Feature,
        TaskShape::Migration,
        TaskShape::Portage,
        TaskShape::Sweep,
        TaskShape::Triage,
    ] {
        assert!(v.requires_contract(), "{v:?} should require a contract");
    }
}

#[test]
fn kind_is_copy() {
    let a = TaskShape::Mechanical;
    let b = a;
    assert_eq!(a, b);
}

/// Explicit enumeration of every `TaskShape` variant. Kept in lockstep
/// with the enum by [`assert_exhaustive`]: a future variant makes that
/// match non-exhaustive and breaks compilation, forcing this list (and
/// the implication coverage below) to be updated rather than silently
/// skipping the new variant.
const ALL_SHAPES: [TaskShape; 9] = [
    TaskShape::TrivialDoc,
    TaskShape::TrivialMechanical,
    TaskShape::Mechanical,
    TaskShape::BugFix,
    TaskShape::Feature,
    TaskShape::Migration,
    TaskShape::Portage,
    TaskShape::Sweep,
    TaskShape::Triage,
];

/// Compile-time guard: exhaustive match (no wildcard) over every
/// variant. A new variant makes this non-exhaustive — the test crate
/// stops compiling until `ALL_SHAPES` is extended to match.
fn assert_exhaustive(shape: TaskShape) {
    match shape {
        TaskShape::TrivialDoc
        | TaskShape::TrivialMechanical
        | TaskShape::Mechanical
        | TaskShape::BugFix
        | TaskShape::Feature
        | TaskShape::Migration
        | TaskShape::Portage
        | TaskShape::Sweep
        | TaskShape::Triage => {}
    }
}

#[test]
fn kind_requires_behavior_anchor_real_infra() {
    assert!(TaskShape::BugFix.requires_behavior_anchor());
    assert!(TaskShape::Feature.requires_behavior_anchor());
    assert!(TaskShape::Migration.requires_behavior_anchor());
}

#[test]
fn kind_requires_behavior_anchor_other_shapes_false() {
    assert!(!TaskShape::TrivialDoc.requires_behavior_anchor());
    assert!(!TaskShape::TrivialMechanical.requires_behavior_anchor());
    assert!(!TaskShape::Mechanical.requires_behavior_anchor());
    assert!(!TaskShape::Portage.requires_behavior_anchor());
    assert!(!TaskShape::Sweep.requires_behavior_anchor());
    assert!(!TaskShape::Triage.requires_behavior_anchor());
}

/// `requires_behavior_anchor` is strictly stronger than
/// `requires_contract`: every variant true under the former must be
/// true under the latter. Enumerated over every variant so a new
/// variant participates (the exhaustiveness guard forces the list to
/// grow with the enum).
#[test]
fn kind_requires_behavior_anchor_implies_requires_contract() {
    for shape in ALL_SHAPES {
        assert_exhaustive(shape);
        if shape.requires_behavior_anchor() {
            assert!(
                shape.requires_contract(),
                "{shape:?}: requires_behavior_anchor must imply requires_contract"
            );
        }
    }
}
