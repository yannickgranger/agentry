use std::path::PathBuf;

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

    for (idx, line) in body.lines().enumerate() {
        assert!(
            !line.starts_with("## "),
            "specs/concepts/orchestration.md must contain no H2 headings in RFC v4 step 1 \
             (they land with backing code in steps 5-8); found H2 at line {}: {:?}",
            idx + 1,
            line
        );
    }
}
