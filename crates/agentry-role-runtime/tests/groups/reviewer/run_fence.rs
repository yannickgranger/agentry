//! Tests for `run_fence` (brief Y.3) — smoke + threshold-folding.

use agentry_role_runtime::precommit_gate::{
    complexity_to_findings, run_fence, unwraps_to_findings, FenceKind, FenceScope, FENCE_MATRIX,
};
use orchestrator_types::review::{FindingOrigin, Severity};
use serde_json::json;
use std::path::Path;

#[test]
fn run_fence_pipeline_does_not_panic() {
    // Smoke: drives the real pipeline against /workspace. The test
    // environment may or may not have `origin/develop` available; both
    // outcomes (empty Vec, Vec with entries) are acceptable. The contract
    // we verify here is "returns Vec<ReviewFinding> without panicking".
    let v = run_fence(Path::new("/workspace"), "develop");
    let _len = v.len();
}

#[test]
fn complexity_emits_one_per_function() {
    let json = json!({
        "functions": [
            { "name": "a", "line": 1, "cognitive": 16 },
            { "name": "b", "line": 30, "cognitive": 25 },
        ],
    });
    let v = complexity_to_findings("src/foo.rs", &json);
    assert_eq!(v.len(), 2);
    for f in &v {
        assert_eq!(f.severity, Severity::Blocker);
        match &f.origin {
            FindingOrigin::Mechanical { rule, tool } => {
                assert_eq!(rule.as_deref(), Some("complexity"));
                assert_eq!(tool, "ra-query");
            }
            other => panic!("expected Mechanical origin, got {other:?}"),
        }
    }
}

#[test]
fn unwraps_emits_one_per_unwrap_site_and_skips_expect() {
    let json = json!({
        "functions": [{
            "name": "f",
            "line": 8,
            "unwraps": [
                { "line": 9, "method": "unwrap" },
                { "line": 11, "method": "expect" },
            ],
        }],
    });
    let v = unwraps_to_findings("src/foo.rs", &json);
    // The expect site is not a finding: the fence's class surface equals
    // clippy's enforced surface — unwrap_used only; expect_used is
    // intentionally unlinted (Cargo.toml workspace lint policy).
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].line, Some(9));
    assert_eq!(v[0].file.as_deref(), Some("src/foo.rs"));
    match &v[0].origin {
        FindingOrigin::Mechanical { rule, .. } => {
            assert_eq!(rule.as_deref(), Some("unwraps"));
        }
        other => panic!("expected Mechanical origin, got {other:?}"),
    }
}

#[test]
fn empty_functions_yields_empty_findings() {
    let empty = json!({"functions": []});
    assert!(complexity_to_findings("x.rs", &empty).is_empty());
    assert!(unwraps_to_findings("x.rs", &empty).is_empty());
}

#[test]
fn missing_functions_field_is_handled() {
    let v = json!({"summary": {}});
    assert!(complexity_to_findings("x.rs", &v).is_empty());
    assert!(unwraps_to_findings("x.rs", &v).is_empty());
}

// ---------- callers fence (Y.4) — synthetic git-repo integration ----------

use std::path::PathBuf;
use std::process::{Command, Stdio};

fn unique_tempdir(tag: &str) -> PathBuf {
    tempfile::Builder::new()
        .prefix(&format!("agentry-fence-test-{tag}-"))
        .tempdir()
        .expect("mkdir")
        .keep()
}

fn run(cmd: &mut Command) {
    let out = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn");
    assert!(
        out.status.success(),
        "{:?} failed: {}",
        cmd,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git(dir: &Path, args: &[&str]) {
    run(Command::new("git").args(args).current_dir(dir));
}

fn init_synthetic_repo(initial_lib: &str) -> PathBuf {
    let bare = unique_tempdir("bare");
    run(Command::new("git").args(["init", "--bare"]).arg(&bare));

    let work = unique_tempdir("work");
    git(&work, &["init", "-b", "develop"]);
    git(&work, &["config", "user.email", "test@example.com"]);
    git(&work, &["config", "user.name", "Test"]);
    let bare_url = bare.to_string_lossy().into_owned();
    git(&work, &["remote", "add", "origin", &bare_url]);

    std::fs::create_dir_all(work.join("src")).expect("mkdir src");
    std::fs::write(
        work.join("Cargo.toml"),
        "[package]\nname = \"synth\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\npath = \"src/lib.rs\"\n",
    )
    .expect("write toml");
    std::fs::write(work.join("src/lib.rs"), initial_lib).expect("write lib");

    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "base"]);
    git(&work, &["push", "-u", "origin", "develop"]);

    git(&work, &["checkout", "-b", "feature"]);
    work
}

/// run_fence must not panic when the workspace lacks `origin/<base>` — the
/// pre-diff worktree creation surfaces as a Blocker finding instead. This
/// is the one stable behaviour we can assert without ra-query backing it.
#[test]
fn callers_fence_emits_finding_when_pre_diff_worktree_unavailable() {
    let scratch = unique_tempdir("noorigin");
    git(&scratch, &["init", "-b", "develop"]);
    git(&scratch, &["config", "user.email", "test@example.com"]);
    git(&scratch, &["config", "user.name", "Test"]);
    std::fs::write(scratch.join("README"), "x").expect("write");
    git(&scratch, &["add", "."]);
    git(&scratch, &["commit", "-m", "init"]);

    // No origin remote → worktree add origin/develop must fail. The fence
    // turns that into an ra_query_unavailable / git-worktree finding.
    let v = run_fence(&scratch, "develop");
    assert!(
        v.iter().any(|f| matches!(
            &f.origin,
            FindingOrigin::Mechanical { rule, .. } if rule.as_deref() == Some("ra_query_unavailable")
        )),
        "expected ra_query_unavailable finding, got {v:?}"
    );
}

/// Diff that modifies an existing pub fn (no addition) must not synthesise
/// a `callers_zero` finding, regardless of whether ra-query callers
/// resolves anything. Verifies the difference()-by-(name,kind,file) shape:
/// line/col drift on an unchanged symbol does not count as a new pub item.
#[test]
fn callers_fence_does_not_fire_on_pub_fn_modification() {
    let work = init_synthetic_repo("pub fn unchanged() -> i32 { 1 }\n");
    // Modify in place — same pub item, different body line offset.
    std::fs::write(
        work.join("src/lib.rs"),
        "// added comment shifts the body\npub fn unchanged() -> i32 { 2 }\n",
    )
    .expect("write");
    git(&work, &["commit", "-am", "modify body"]);

    let v = run_fence(&work, "develop");
    assert!(
        !v.iter().any(|f| matches!(
            &f.origin,
            FindingOrigin::Mechanical { rule, .. } if rule.as_deref() == Some("callers_zero")
        )),
        "no callers_zero finding expected for pure-modification diff, got {v:?}"
    );
}

/// Diff that does NOT touch any `*.rs` file outside tests/ has no changed
/// files → callers fence has nothing to check → run_fence returns no
/// callers_zero / callers_unresolved findings.
#[test]
fn callers_fence_silent_on_empty_rust_diff() {
    let work = init_synthetic_repo("pub fn already() {}\n");
    // Add only a non-Rust file.
    std::fs::write(work.join("notes.md"), "hello").expect("write");
    git(&work, &["add", "notes.md"]);
    git(&work, &["commit", "-m", "docs"]);

    let v = run_fence(&work, "develop");
    let callers_findings: Vec<_> = v
        .iter()
        .filter(|f| {
            matches!(
                &f.origin,
                FindingOrigin::Mechanical { rule, .. }
                    if matches!(rule.as_deref(), Some("callers_zero") | Some("callers_unresolved"))
            )
        })
        .collect();
    assert!(
        callers_findings.is_empty(),
        "no callers fence findings expected on non-Rust diff, got {callers_findings:?}"
    );
}

// ---------- fail-closed wiring (Y.5) ----------

fn assert_single_ra_query_unavailable_blocker(v: &[orchestrator_types::ReviewFinding]) {
    assert_eq!(
        v.len(),
        1,
        "fail-closed must emit exactly ONE finding, got {v:?}"
    );
    assert_eq!(v[0].severity, Severity::Blocker);
    match &v[0].origin {
        FindingOrigin::Mechanical { tool, rule } => {
            assert_eq!(tool, "ra-query");
            assert_eq!(rule.as_deref(), Some("ra_query_unavailable"));
        }
        other => panic!("expected Mechanical origin, got {other:?}"),
    }
}

/// Y.5 fail-closed: when `git diff origin/<base>...HEAD` fails (no `origin`
/// remote configured), `run_fence` must return exactly ONE Blocker finding
/// with `rule = ra_query_unavailable` — substrate failure suppresses any
/// other findings.
#[test]
fn fail_closed_emits_single_blocker_when_git_diff_fails() {
    let scratch = unique_tempdir("fc-git");
    git(&scratch, &["init", "-b", "develop"]);
    git(&scratch, &["config", "user.email", "test@example.com"]);
    git(&scratch, &["config", "user.name", "Test"]);
    std::fs::write(scratch.join("README"), "x").expect("write");
    git(&scratch, &["add", "."]);
    git(&scratch, &["commit", "-m", "init"]);

    let v = run_fence(&scratch, "develop");
    assert_single_ra_query_unavailable_blocker(&v);
}

/// Y.5 fail-closed: when `run_ra_query` fails for any reason (here: ra-query
/// can't parse a bogus Rust file in the diff, OR ra-query isn't installed
/// at all and the spawn errors), `run_fence` returns exactly ONE Blocker
/// finding with `rule = ra_query_unavailable`. Both paths route through
/// the same fail-closed branch.
#[test]
fn fail_closed_emits_single_blocker_when_ra_query_fails() {
    let work = init_synthetic_repo("// base\n");
    // Replace lib.rs with content ra-query cannot parse. If ra-query is
    // installed, it exits non-zero (parse error). If it isn't installed,
    // the spawn errors. Either way, run_ra_query returns Err and run_fence
    // routes through the fail-closed branch.
    std::fs::write(work.join("src/lib.rs"), "this is not valid rust @@ &&\n").expect("write");
    git(&work, &["commit", "-am", "garbage"]);

    let v = run_fence(&work, "develop");
    assert_single_ra_query_unavailable_blocker(&v);
}

/// Regression for v3 reviewer blocker: a pure-body modification of an
/// existing pub fn (3 pre-existing pub items kept, 0 added) must NEVER
/// produce callers_zero blockers — even if pub-surface resolution fails
/// on the pre worktree side. The v2 cascade bug emitted N false-positive
/// callers_zero blockers on pre-existing items when the pre vec came
/// back silently empty; v3 short-circuits to a single
/// `pub_surface_unresolved` meta-finding instead.
#[test]
fn callers_fence_no_cascade_on_pure_body_modification() {
    let initial = "pub fn alpha() {}\npub fn beta() {}\npub fn gamma() {}\n";
    let work = init_synthetic_repo(initial);
    // Modify only the body of `beta`; alpha/gamma untouched as pub items.
    std::fs::write(
        work.join("src/lib.rs"),
        "pub fn alpha() {}\npub fn beta() -> i32 { 7 }\npub fn gamma() {}\n",
    )
    .expect("write");
    git(&work, &["commit", "-am", "modify beta body"]);

    let v = run_fence(&work, "develop");
    let zero_count = v
        .iter()
        .filter(|f| {
            matches!(
                &f.origin,
                FindingOrigin::Mechanical { rule, .. }
                    if rule.as_deref() == Some("callers_zero")
            )
        })
        .count();
    assert_eq!(
        zero_count, 0,
        "pre-existing pub items must never produce callers_zero blockers; got {v:?}"
    );
}

// ---------- FenceScope parity (INV-reviewer_fence-scope-parity) ----------

/// FENCE_MATRIX policy: unwraps row must carry AllChanged so the fence
/// scans tests/ files (parity with clippy --all-targets).
#[test]
fn fence_matrix_unwraps_has_all_changed_scope() {
    let entry = FENCE_MATRIX
        .iter()
        .find(|(k, _, _, _)| *k == FenceKind::Unwraps)
        .expect("unwraps row in FENCE_MATRIX");
    assert_eq!(
        entry.3,
        FenceScope::AllChanged,
        "unwraps fence must use AllChanged scope for INV-reviewer_fence-scope-parity"
    );
}

/// FENCE_MATRIX policy: complexity and callers-zero rows must keep SrcOnly
/// (their enforcement surfaces do not lint test code).
#[test]
fn fence_matrix_complexity_and_callers_zero_have_src_only_scope() {
    for kind in [FenceKind::Complexity, FenceKind::CallersZero] {
        let entry = FENCE_MATRIX
            .iter()
            .find(|(k, _, _, _)| *k == kind)
            .unwrap_or_else(|| panic!("{kind:?} missing from FENCE_MATRIX"));
        assert_eq!(
            entry.3,
            FenceScope::SrcOnly,
            "{kind:?} must use SrcOnly scope"
        );
    }
}

/// Build a synthetic repo that includes a `tests/` directory.
/// Base (develop): `tests/integration.rs` with `base_tests_content`.
/// Returns the work-dir at a new `feature` branch.
fn init_synthetic_repo_with_tests(base_tests_content: &str) -> PathBuf {
    let bare = unique_tempdir("bare-scope");
    run(Command::new("git").args(["init", "--bare"]).arg(&bare));

    let work = unique_tempdir("work-scope");
    git(&work, &["init", "-b", "develop"]);
    git(&work, &["config", "user.email", "test@example.com"]);
    git(&work, &["config", "user.name", "Test"]);
    let bare_url = bare.to_string_lossy().into_owned();
    git(&work, &["remote", "add", "origin", &bare_url]);

    std::fs::create_dir_all(work.join("src")).expect("mkdir src");
    std::fs::create_dir_all(work.join("tests")).expect("mkdir tests");
    std::fs::write(
        work.join("Cargo.toml"),
        "[package]\nname = \"synth\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[lib]\npath = \"src/lib.rs\"\n",
    ).expect("write Cargo.toml");
    std::fs::write(work.join("src/lib.rs"), "// clean lib\n").expect("write lib.rs");
    std::fs::write(work.join("tests/integration.rs"), base_tests_content).expect("write tests");

    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "base"]);
    git(&work, &["push", "-u", "origin", "develop"]);
    git(&work, &["checkout", "-b", "feature"]);
    work
}

/// Functional: when only a `tests/` file is changed and it contains an unwrap,
/// `run_fence` must return at least one Blocker (either an `unwraps` finding
/// when ra-query is present, or `ra_query_unavailable` when it is absent —
/// the latter only fires because the AllChanged scope causes the file to be
/// passed to the fence at all).
/// Pre-scope-fix the tests/-only diff produced zero findings (the file was
/// filtered out before ra-query was ever invoked).
#[test]
fn fence_scope_unwrap_in_tests_only_diff_yields_blocker() {
    let work = init_synthetic_repo_with_tests("// clean test\n");
    std::fs::write(
        work.join("tests/integration.rs"),
        "fn test_fn() { let v: Option<i32> = None; let _ = v.unwrap(); }\n",
    )
    .expect("write");
    git(&work, &["commit", "-am", "add unwrap in tests file"]);

    let v = run_fence(&work, "develop");
    let has_blocker = v.iter().any(|f| matches!(f.severity, Severity::Blocker));
    assert!(
        has_blocker,
        "tests/-only diff with unwrap must yield a Blocker; got {v:?}"
    );
}

/// Functional: a clean `tests/` diff (no unwraps) must not produce any
/// `rule = \"unwraps\"` findings regardless of whether ra-query is installed.
#[test]
fn fence_scope_clean_tests_diff_yields_no_unwraps_findings() {
    let work = init_synthetic_repo_with_tests("// base\n");
    std::fs::write(work.join("tests/integration.rs"), "// updated comment\n").expect("write");
    git(&work, &["commit", "-am", "clean tests change"]);

    let v = run_fence(&work, "develop");
    let unwraps_findings: Vec<_> = v
        .iter()
        .filter(|f| {
            matches!(&f.origin, FindingOrigin::Mechanical { rule, .. }
                if rule.as_deref() == Some("unwraps"))
        })
        .collect();
    assert!(
        unwraps_findings.is_empty(),
        "clean tests/ diff must produce no unwraps findings; got {unwraps_findings:?}"
    );
}

/// A pub item MOVED between files in one diff (deleted from its old module,
/// added verbatim in a new one) is a relocation, not a new pub — the callers
/// fence must not synthesise a `callers_zero` Blocker for it even when the
/// item has zero callers (the brf_work_1906 Portage scar: a spec-anchored
/// zero-caller placeholder moved crates and was flagged dead-on-arrival).
#[test]
fn callers_fence_does_not_fire_on_relocated_pub_item() {
    let work = init_synthetic_repo("pub struct Placeholder;\npub fn used() -> i32 { 1 }\n");
    // Move Placeholder out of lib.rs into a new module file.
    std::fs::write(
        work.join("src/lib.rs"),
        "pub mod moved;\npub fn used() -> i32 { 1 }\n",
    )
    .expect("write lib");
    std::fs::write(work.join("src/moved.rs"), "pub struct Placeholder;\n").expect("write moved");
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "relocate Placeholder"]);

    let v = run_fence(&work, "develop");
    assert!(
        !v.iter().any(|f| matches!(
            &f.origin,
            FindingOrigin::Mechanical { rule, .. } if rule.as_deref() == Some("callers_zero")
        ) && f.message.contains("Placeholder")),
        "relocated pub item must not produce a callers_zero finding, got {v:?}"
    );
}
