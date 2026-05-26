//! Tests for assert_workspace_cwd, the startup-time CWD guard added in #958
//! slice 2. The runner binary's run() is not pub, so the guard logic is
//! extracted to a pub fn in lib.rs and tested here.
//!
//! serial_test is not a dev-dependency of this crate, so the two tests run
//! in parallel with the rest of the test suite. The
//! assert_workspace_cwd_changes_cwd_on_valid_dir test mutates the
//! process-global current directory: a combined single test would hide which
//! assertion failed, so two separate tests are kept despite the small
//! parallel-test interaction risk. In practice the risk is low because no
//! other test in this crate depends on the value of current_dir().

use agentry_role_runtime::sandbox::assert_workspace_cwd;

#[test]
fn assert_workspace_cwd_errors_on_missing_dir() {
    let result = assert_workspace_cwd("/nonexistent/workspace");
    let msg = result.expect_err("expected Err for missing dir — guard must fail on ENOENT");
    assert!(
        msg.contains("No such file or directory") || msg.contains("os error 2"),
        "error message should mention ENOENT: {msg}"
    );
}

#[test]
fn assert_workspace_cwd_changes_cwd_on_valid_dir() {
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let path = tmp.path().to_path_buf();
    let result = assert_workspace_cwd(path.to_str().expect("utf-8 path"));
    assert!(result.is_ok(), "expected Ok for valid dir: {result:?}");
    let cwd = std::env::current_dir().expect("current_dir");
    assert_eq!(
        cwd.canonicalize().unwrap_or(cwd.clone()),
        path.canonicalize().unwrap_or(path.clone()),
        "cwd should equal the tempdir path after assert_workspace_cwd"
    );
}
