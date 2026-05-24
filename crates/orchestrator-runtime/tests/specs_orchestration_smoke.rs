use std::path::PathBuf;

/// Smoke test for `specs/concepts/orchestration.md`.
///
/// Origin: RFC v4 step 1 introduced this test as the spec's Behavior
/// anchor when the file was H1-only scaffold. RFC v4 step 3 lands the
/// first H2 (`## DaemonAdapters`) WITH its backing code per the spec
/// landing discipline, so the original no-H2 invariant has served its
/// purpose. This test now asserts the durable smoke invariants only:
/// the file exists at the workspace root and starts with the `# Orchestration`
/// H1.
#[test]
fn orchestration_spec_exists_and_parses_clean() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR");
    let spec_path = workspace_root.join("specs/concepts/orchestration.md");

    assert!(
        spec_path.exists(),
        "specs/concepts/orchestration.md not found at {}",
        spec_path.display()
    );

    let body = std::fs::read_to_string(&spec_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", spec_path.display()));

    assert!(
        body.starts_with("# Orchestration"),
        "specs/concepts/orchestration.md must start with `# Orchestration` (H1); \
         got first line: {:?}",
        body.lines().next().unwrap_or("")
    );
}
