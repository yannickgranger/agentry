//! Peer integration test for the dummy post-mortem-clusterer runner
//! (#599b). Drives `write_dummy_lesson` against a tempdir workspace and
//! asserts that the lesson markdown lands in the right place with the
//! expected YAML frontmatter shape.

use std::fs;

use agentry_role_runtime::post_mortem_clusterer::write_dummy_lesson;
use tempfile::TempDir;

#[test]
fn writes_lesson_markdown_to_workspace_lessons_dir() {
    let workspace = TempDir::new().expect("tempdir");
    let failed_brief_id = "brf_work_test_failure";

    let path = write_dummy_lesson(workspace.path(), failed_brief_id).expect("write");

    // Lessons dir was created.
    let lessons_dir = workspace.path().join("lessons");
    assert!(lessons_dir.is_dir(), "lessons/ dir not created");

    // Exactly one *.md file present.
    let entries: Vec<_> = fs::read_dir(&lessons_dir)
        .expect("read_dir")
        .filter_map(Result::ok)
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.to_string_lossy() == "md")
        })
        .collect();
    assert_eq!(entries.len(), 1, "expected exactly one .md file");

    // The returned path matches the on-disk file.
    assert_eq!(entries[0].path(), path);

    // File name shape: lsn_<8 hex>.md
    let name = path
        .file_name()
        .expect("file_name")
        .to_string_lossy()
        .into_owned();
    assert!(
        name.starts_with("lsn_"),
        "file name {name} not prefixed lsn_"
    );
    assert!(name.ends_with(".md"), "file name {name} not suffixed .md");

    // Parseable as YAML frontmatter: starts with `---\n`, has a closing
    // `---\n`, and the kind/status/evidence fields appear inside.
    let body = fs::read_to_string(&path).expect("read body");
    assert!(
        body.starts_with("---\n"),
        "missing leading frontmatter delimiter"
    );
    let after_first = &body[4..];
    let close_idx = after_first
        .find("\n---\n")
        .or_else(|| after_first.find("\n---"))
        .expect("missing closing frontmatter delimiter");
    let frontmatter = &after_first[..close_idx];

    // kind is RepeatedFailure (snake_case round-trip).
    assert!(
        frontmatter.contains("kind: repeated_failure"),
        "kind field missing or wrong:\n{frontmatter}"
    );

    // evidence list contains the failed_brief_id.
    assert!(
        frontmatter.contains(failed_brief_id),
        "evidence missing failed_brief_id:\n{frontmatter}"
    );
    assert!(
        frontmatter.contains("evidence:"),
        "evidence key missing:\n{frontmatter}"
    );

    // id field matches the stem of the file name.
    let stem = name.strip_suffix(".md").expect("strip .md");
    assert!(
        frontmatter.contains(&format!("id: {stem}")),
        "id field missing or mismatched:\n{frontmatter}"
    );
}
