//! Unit tests for the dispatch-time contract-anchor resolution gate (#1966).
//!
//! Tests the pure helper `check_dispatch_contract_anchors` directly without
//! driving a full captain dispatch invocation — matching the pattern in
//! `dispatch_verb_freshness.rs`. Forge, Redis, and cfdb are not needed.

use orchestrator_runtime::captain_freshness::check_dispatch_contract_anchors;
use orchestrator_types::{
    Assertion, AssertionAnchor, AssertionId, Brief, BriefId, Contract, VersionedRef,
};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

fn write_spec(dir: &Path, name: &str, body: &str) {
    std::fs::write(dir.join(name), body).expect("write spec fixture");
}

fn brief_with_contract(contract: Contract) -> Brief {
    let mut brief = Brief::new(
        "test-captain",
        VersionedRef::new("agentry-self-host-v0", 1),
        serde_json::json!({"target_repo": "yg/agentry", "base_branch": "develop"}),
    );
    brief.contract = Some(contract);
    brief
}

fn contract_with_assertions(assertions: Vec<Assertion>) -> Contract {
    Contract {
        brief_id: BriefId("test-brief-001".into()),
        assertions,
        precursor_artifacts: vec![],
    }
}

fn spec_concept_assertion(id: &str, file: &str, section: &str) -> Assertion {
    Assertion {
        id: AssertionId(id.into()),
        prose: format!("test assertion {id}"),
        anchor: AssertionAnchor::SpecConcept {
            path: PathBuf::from(file),
            section: section.into(),
        },
    }
}

fn cfdb_assertion(id: &str, qname: &str) -> Assertion {
    Assertion {
        id: AssertionId(id.into()),
        prose: format!("cfdb assertion {id}"),
        anchor: AssertionAnchor::Cfdb {
            qname: qname.into(),
        },
    }
}

// ---- failing case ---------------------------------------------------------

#[test]
fn spec_concept_anchor_matching_no_heading_fails_with_id_and_nearest_hint() {
    let dir = tempdir().expect("tmp");
    // Spec file has multi-word headings; the requested section omits a word.
    // The nearest-heading heuristic works on word overlap, so use hyphenated
    // headings that split into multiple tokens.
    let spec_body = concat!(
        "# Captain Freshness\n\n",
        "#### Dispatch-time contract-anchor resolution\n\nbody\n\n",
        "#### VerbFreshness behavior\n\nbody\n",
    );
    write_spec(dir.path(), "captain_freshness.md", spec_body);

    // Anchor requests "Dispatch-time anchor resolution" — similar but not
    // identical to the real heading (missing "contract"). No exact match.
    let assertions = vec![spec_concept_assertion(
        "A1",
        "captain_freshness.md",
        "Dispatch-time anchor resolution",
    )];
    let brief = brief_with_contract(contract_with_assertions(assertions));

    let (failures, cfdb_skipped) = check_dispatch_contract_anchors(&brief, dir.path());

    assert_eq!(cfdb_skipped, 0, "no cfdb anchors in this brief");
    assert_eq!(failures.len(), 1, "expected one failure, got {failures:?}");

    let (id, reason, hint) = &failures[0];
    assert_eq!(id.0, "A1", "wrong assertion id");
    assert!(
        reason.contains("no heading matching"),
        "reason should name the missing heading; got: {reason}"
    );
    // "Dispatch-time anchor resolution" shares "Dispatch", "time", "anchor",
    // "resolution" with "Dispatch-time contract-anchor resolution" → overlap 4.
    // The heuristic should suggest the closest real heading.
    let hint = hint
        .as_ref()
        .expect("expected a nearest-heading suggestion");
    assert!(
        hint.contains("Dispatch-time"),
        "nearest-heading hint should identify the closest heading; got: {hint}"
    );
}

// ---- passing case ----------------------------------------------------------

#[test]
fn all_spec_concept_anchors_resolved_passes_gate() {
    let dir = tempdir().expect("tmp");
    let spec_body = concat!(
        "# Captain Freshness\n\n",
        "#### Dispatch-time contract-anchor resolution\n\nbody\n\n",
        "## VerbFreshnessOutcome\n\nbody\n",
    );
    write_spec(dir.path(), "captain_freshness.md", spec_body);

    let assertions = vec![
        spec_concept_assertion(
            "A1",
            "captain_freshness.md",
            "Dispatch-time contract-anchor resolution",
        ),
        spec_concept_assertion("A2", "captain_freshness.md", "VerbFreshnessOutcome"),
    ];
    let brief = brief_with_contract(contract_with_assertions(assertions));

    let (failures, cfdb_skipped) = check_dispatch_contract_anchors(&brief, dir.path());

    assert!(
        failures.is_empty(),
        "expected no failures when all headings exist; got {failures:?}"
    );
    assert_eq!(cfdb_skipped, 0);
}

// ---- cfdb fail-open -------------------------------------------------------

#[test]
fn cfdb_anchors_are_skipped_not_failed() {
    let dir = tempdir().expect("tmp");
    // No spec files needed — cfdb anchors skip before touching the file system.
    let assertions = vec![
        cfdb_assertion(
            "A1",
            "orchestrator_runtime::anchor_resolver::resolve_assertion",
        ),
        cfdb_assertion("A2", "orchestrator_runtime::SomeOtherType"),
    ];
    let brief = brief_with_contract(contract_with_assertions(assertions));

    let (failures, cfdb_skipped) = check_dispatch_contract_anchors(&brief, dir.path());

    assert!(
        failures.is_empty(),
        "cfdb anchors must not surface as failures (fail-open); got {failures:?}"
    );
    assert_eq!(
        cfdb_skipped, 2,
        "both cfdb anchors should be counted as skipped"
    );
}

// ---- mixed: cfdb + spec_concept ------------------------------------------

#[test]
fn mixed_anchors_fail_only_on_bad_spec_concept() {
    let dir = tempdir().expect("tmp");
    let spec_body = "# Contract\n\n## Assertion\n\nbody\n";
    write_spec(dir.path(), "brief_contract.md", spec_body);

    let assertions = vec![
        cfdb_assertion("A1", "some::Qname"), // skipped (fail-open)
        spec_concept_assertion("A2", "brief_contract.md", "Assertion"), // resolves
        spec_concept_assertion("A3", "brief_contract.md", "NonExistent"), // fails
    ];
    let brief = brief_with_contract(contract_with_assertions(assertions));

    let (failures, cfdb_skipped) = check_dispatch_contract_anchors(&brief, dir.path());

    assert_eq!(cfdb_skipped, 1, "one cfdb anchor should be skipped");
    assert_eq!(failures.len(), 1, "only the missing heading should fail");
    assert_eq!(failures[0].0 .0, "A3", "wrong failing assertion id");
}

// ---- no contract ----------------------------------------------------------

#[test]
fn no_contract_returns_empty_pass() {
    let dir = tempdir().expect("tmp");
    let brief = Brief::new(
        "test-captain",
        VersionedRef::new("agentry-self-host-v0", 1),
        serde_json::json!({}),
    );
    // brief.contract is None by default.

    let (failures, cfdb_skipped) = check_dispatch_contract_anchors(&brief, dir.path());

    assert!(failures.is_empty());
    assert_eq!(cfdb_skipped, 0);
}
