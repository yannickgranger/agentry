use std::path::PathBuf;

/// Smoke test for `specs/concepts/captain_cli.md`.
///
/// Origin: issue #1033 introduced this test as the spec's Behavior
/// anchor. The spec covers the captain binary's command-dispatch
/// surface; its only `pub struct/enum/trait/type` anchor is
/// `## MemoryAction` (moved from `lessons.md`). All other content is
/// bounded-context prose plus the descriptive sub-command roster.
/// This test asserts the durable smoke invariants only: the file
/// exists at the workspace root and starts with the `# Captain CLI`
/// H1.
#[test]
fn captain_cli_spec_exists_and_parses_clean() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR");
    let spec_path = workspace_root.join("specs/concepts/captain_cli.md");

    assert!(
        spec_path.exists(),
        "specs/concepts/captain_cli.md not found at {}",
        spec_path.display()
    );

    let body = std::fs::read_to_string(&spec_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", spec_path.display()));

    assert!(
        body.starts_with("# Captain CLI"),
        "specs/concepts/captain_cli.md must start with `# Captain CLI` (H1); \
         got first line: {:?}",
        body.lines().next().unwrap_or("")
    );

    assert!(
        body.contains("\n## MemoryAction\n"),
        "specs/concepts/captain_cli.md must contain `## MemoryAction` H2 \
         (anchors `pub enum MemoryAction` in crates/orchestrator-runtime/src/bin/captain.rs)",
    );
}
