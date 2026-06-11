//! Tests for the pr-rebaser-runner pure helpers (EPIC #161 wave-bash port).
//! The workspace's `arch-ban-inline-cfg-test-in-src.cypher` rule (PR #295)
//! forbids inline `#[cfg(test)] mod tests` blocks in `src/`, so this is a
//! separate test-crate file (mirrors `ci_watcher_runner_test.rs`).

use agentry_role_runtime::pr_rebaser::{
    build_pr_url, build_rebaser_handoff_payload, classify_rebase, compose_remote_url,
    parse_rebaser_payload, parse_unmerged_files, push_force_with_lease_args, rebase_onto_base_argv,
    FailureCause, PayloadError, RebaseOutcome, RebaserPayload,
};
use serde_json::json;

#[test]
fn parse_rebaser_payload_happy_path() {
    let bundle = json!({
        "brief": {
            "payload": {
                "target_repo": "yg/agentry",
                "pr_number": 42,
                "branch": "auto/brf_work_1_foo",
                "base_branch": "develop",
                "forge_host": "agency.lab:3000",
            }
        }
    });
    let p = parse_rebaser_payload(&bundle).expect("payload parses");
    assert_eq!(
        p,
        RebaserPayload {
            target_repo: "yg/agentry".into(),
            pr_number: 42,
            branch: "auto/brf_work_1_foo".into(),
            base_branch: "develop".into(),
            forge_host: "agency.lab:3000".into(),
        }
    );
}

#[test]
fn parse_rebaser_payload_applies_optional_defaults() {
    // Branch + forge_host are now both required (substrate gap #588 fence);
    // every other field still falls back to a sane default.
    let bundle = json!({
        "brief": {
            "payload": {
                "branch": "auto/feature-x",
                "forge_host": "agency.lab:3000",
            }
        }
    });
    let p = parse_rebaser_payload(&bundle).expect("payload parses with defaults");
    assert_eq!(p.target_repo, "yg/agentry");
    assert_eq!(p.pr_number, 0);
    assert_eq!(p.branch, "auto/feature-x");
    assert_eq!(p.base_branch, "develop");
    assert_eq!(p.forge_host, "agency.lab:3000");
}

#[test]
fn parse_rebaser_payload_pr_number_string_form() {
    // Bash `jq -r` returns the value as a string; the runner accepts both
    // numeric and string forms so a forge that quotes IDs still parses.
    let bundle = json!({
        "brief": {
            "payload": {
                "branch": "auto/x",
                "pr_number": "137",
                "forge_host": "agency.lab:3000",
            }
        }
    });
    let p = parse_rebaser_payload(&bundle).expect("payload parses");
    assert_eq!(p.pr_number, 137);
}

#[test]
fn parse_rebaser_payload_missing_branch_is_error() {
    let bundle = json!({
        "brief": {
            "payload": {
                "target_repo": "yg/agentry",
                "pr_number": 7,
                "forge_host": "agency.lab:3000",
            }
        }
    });
    assert_eq!(
        parse_rebaser_payload(&bundle),
        Err(PayloadError::MissingBranch)
    );
}

#[test]
fn parse_rebaser_payload_empty_branch_is_error() {
    let bundle = json!({
        "brief": {
            "payload": {
                "branch": "",
                "forge_host": "agency.lab:3000",
            }
        }
    });
    assert_eq!(
        parse_rebaser_payload(&bundle),
        Err(PayloadError::MissingBranch)
    );
}

#[test]
fn parse_rebaser_payload_missing_forge_host_is_hard_error() {
    // Fence for substrate gap #588: the daemon's spawner cascade guarantees
    // brief.payload.forge_host is populated. A bundle that arrives without
    // it MUST surface a structured error instead of silently falling back to
    // a placeholder hostname.
    let bundle = json!({
        "brief": {
            "payload": {
                "branch": "auto/x",
            }
        }
    });
    assert_eq!(
        parse_rebaser_payload(&bundle),
        Err(PayloadError::MissingForgeHost),
    );
}

#[test]
fn parse_rebaser_payload_empty_forge_host_is_hard_error() {
    let bundle = json!({
        "brief": {
            "payload": {
                "branch": "auto/x",
                "forge_host": "",
            }
        }
    });
    assert_eq!(
        parse_rebaser_payload(&bundle),
        Err(PayloadError::MissingForgeHost),
    );
}

#[test]
fn rebaser_payload_error_cause_slug_is_stable() {
    assert_eq!(
        PayloadError::MissingBranch.cause(),
        "branch_missing_in_bundle",
    );
    assert_eq!(
        PayloadError::MissingForgeHost.cause(),
        "forge_host_missing_in_bundle",
    );
}

#[test]
fn rebase_onto_base_argv_carries_autostash() {
    // Regression fence (mirrors shipper #1597/#1598): the rebaser worktree
    // can carry uncommitted scratch, so the rebase MUST pass --autostash or
    // it aborts Fatal on a dirty index instead of rebasing the committed
    // branch. Must target origin/<base_branch>.
    let argv = rebase_onto_base_argv("develop");
    assert_eq!(argv.first().map(String::as_str), Some("rebase"));
    assert!(
        argv.iter().any(|a| a == "--autostash"),
        "rebase argv must carry --autostash, got {argv:?}"
    );
    assert!(
        argv.iter().any(|a| a == "origin/develop"),
        "rebase must target origin/<base_branch>, got {argv:?}"
    );
}

#[test]
fn failure_cause_slugs_are_stable() {
    // Operator-facing observability surface (issues #1176, #1189). These
    // strings appear in `Verdict.reason` as `cause:<slug>` and in the
    // `agentry:brief:<id>:trace` Done event's `reason.cause` field.
    // Renaming any variant silently breaks log-grep, dashboards, and
    // any downstream classifier that pattern-matches on the slug —
    // hence the test locks the wire form.
    assert_eq!(FailureCause::WorkspaceMissing.slug(), "workspace_missing");
    assert_eq!(
        FailureCause::CdWorkspaceFailed.slug(),
        "cd_workspace_failed"
    );
    assert_eq!(
        FailureCause::GitFetchBaseFailed.slug(),
        "git_fetch_base_failed"
    );
    assert_eq!(
        FailureCause::GitFetchBranchFailed.slug(),
        "git_fetch_branch_failed"
    );
    assert_eq!(
        FailureCause::GitCheckoutFailed.slug(),
        "git_checkout_failed"
    );
    assert_eq!(
        FailureCause::GitRebaseSpawnFailed.slug(),
        "git_rebase_spawn_failed"
    );
    assert_eq!(FailureCause::GitRebaseFatal.slug(), "git_rebase_fatal");
    assert_eq!(
        FailureCause::GiteaTokenMissing.slug(),
        "gitea_token_missing"
    );
    assert_eq!(FailureCause::GitPushFailed.slug(), "git_push_failed");
    assert_eq!(
        FailureCause::GitPushSpawnFailed.slug(),
        "git_push_spawn_failed"
    );
}

#[test]
fn failure_cause_slugs_are_unique() {
    // Regression guard against two variants accidentally sharing a slug
    // — that would silently merge two distinct failure modes into one
    // operator-visible string and defeat the diagnostic intent of #1176.
    let all = [
        FailureCause::WorkspaceMissing,
        FailureCause::CdWorkspaceFailed,
        FailureCause::GitFetchBaseFailed,
        FailureCause::GitFetchBranchFailed,
        FailureCause::GitCheckoutFailed,
        FailureCause::GitRebaseSpawnFailed,
        FailureCause::GitRebaseFatal,
        FailureCause::GiteaTokenMissing,
        FailureCause::GitPushFailed,
        FailureCause::GitPushSpawnFailed,
    ];
    let mut slugs: Vec<&'static str> = all.iter().map(FailureCause::slug).collect();
    slugs.sort_unstable();
    let total = slugs.len();
    slugs.dedup();
    assert_eq!(
        slugs.len(),
        total,
        "FailureCause::slug() must be unique per variant; found a collision"
    );
}

#[test]
fn compose_remote_url_shape() {
    let url = compose_remote_url("agency.lab:3000", "yg/agentry", "abc123");
    assert_eq!(url, "https://oauth2:abc123@agency.lab:3000/yg/agentry.git",);
}

#[test]
fn compose_remote_url_handles_alt_forge_host() {
    let url = compose_remote_url("agency.lab", "owner/repo", "T0KEN");
    assert_eq!(url, "https://oauth2:T0KEN@agency.lab/owner/repo.git");
}

#[test]
fn parse_unmerged_files_porcelain_v2_conflicts() {
    // Porcelain v2 conflict line shape:
    //   u <X><Y> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
    let status = "\
1 .M N... 100644 100644 100644 abc def src/clean.rs\n\
u UU N... 100644 100644 100644 100644 aaa bbb ccc crates/foo/src/lib.rs\n\
u UU N... 100644 100644 100644 100644 ddd eee fff crates/bar/Cargo.toml\n";
    let files = parse_unmerged_files(status);
    assert_eq!(
        files,
        vec![
            "crates/foo/src/lib.rs".to_string(),
            "crates/bar/Cargo.toml".to_string(),
        ]
    );
}

#[test]
fn parse_unmerged_files_empty_status() {
    assert!(parse_unmerged_files("").is_empty());
}

#[test]
fn parse_unmerged_files_no_conflicts() {
    let status = "\
1 .M N... 100644 100644 100644 abc def src/clean.rs\n\
1 M. N... 100644 100644 100644 abc def src/staged.rs\n";
    assert!(parse_unmerged_files(status).is_empty());
}

#[test]
fn push_force_with_lease_args_shape() {
    // #1341/#1391: the downstream push MUST carry `-c http.sslVerify=false`
    // (agency.lab self-signed cert) ahead of the push subcommand, alongside
    // the force-with-lease (#1356) safe-rework push.
    assert_eq!(
        push_force_with_lease_args("auto/x"),
        vec![
            "-c".to_string(),
            "http.sslVerify=false".to_string(),
            "push".to_string(),
            "--force-with-lease".to_string(),
            "origin".to_string(),
            "auto/x".to_string(),
        ]
    );
}

#[test]
fn classify_rebase_success_on_zero_exit() {
    assert_eq!(classify_rebase(0, ""), RebaseOutcome::Success);
    // Even with a non-empty status, a 0 exit means the rebase succeeded —
    // unrelated dirt in the worktree (shouldn't happen on a fresh clone but
    // defensive) does not flip the outcome.
    assert_eq!(
        classify_rebase(0, "u UU N... 100644 100644 100644 100644 a b c f.rs\n"),
        RebaseOutcome::Success,
    );
}

#[test]
fn classify_rebase_conflict_on_nonzero_with_unmerged() {
    let status = "u UU N... 100644 100644 100644 100644 a b c crates/foo/lib.rs\n";
    assert_eq!(classify_rebase(1, status), RebaseOutcome::Conflict);
    assert_eq!(classify_rebase(128, status), RebaseOutcome::Conflict);
}

// ---------- handoff payload shape tests (#1799 R3) ----------
//
// Pins the wire shape the rebaser emits after a successful push. The
// ci-watcher's find_shipper_message lookup expects pr_number + pr_url +
// head_sha — same as the shipper. These tests lock the field names so a
// rename does not silently break the downstream lookup.

#[test]
fn build_rebaser_handoff_payload_carries_pr_number_pr_url_head_sha() {
    let payload = build_rebaser_handoff_payload(
        42,
        "https://agency.lab:3000/yg/agentry/pulls/42",
        "deadbeef",
    );
    assert_eq!(payload.get("pr_number").and_then(|v| v.as_i64()), Some(42));
    assert_eq!(
        payload.get("pr_url").and_then(|v| v.as_str()),
        Some("https://agency.lab:3000/yg/agentry/pulls/42"),
    );
    assert_eq!(
        payload.get("head_sha").and_then(|v| v.as_str()),
        Some("deadbeef"),
    );
}

#[test]
fn build_rebaser_handoff_payload_does_not_carry_new_head_sha() {
    // Regression guard: the old code emitted `new_head_sha` (wrong field
    // name); find_shipper_message reads `head_sha`. Ensure the old key
    // is absent so the ci-watcher does not silently read an empty sha.
    let payload = build_rebaser_handoff_payload(1, "https://host/r/pulls/1", "sha");
    assert!(
        payload.get("new_head_sha").is_none(),
        "handoff payload must not carry 'new_head_sha'; use 'head_sha'"
    );
}

#[test]
fn build_pr_url_constructs_forge_web_url() {
    assert_eq!(
        build_pr_url("agency.lab:3000", "yg/agentry", 42),
        "https://agency.lab:3000/yg/agentry/pulls/42",
    );
}

#[test]
fn build_pr_url_works_without_port() {
    assert_eq!(
        build_pr_url("agency.lab", "owner/repo", 7),
        "https://agency.lab/owner/repo/pulls/7",
    );
}

#[test]
fn classify_rebase_fatal_on_nonzero_without_unmerged() {
    // Non-zero rebase exit but porcelain v2 reports no conflict entries —
    // detached HEAD, missing ref, etc. The runner must NOT classify this
    // as a conflict (which would request human review) — it's a substrate
    // failure that should fall through to `done failed`.
    assert_eq!(classify_rebase(1, ""), RebaseOutcome::Fatal);
    assert_eq!(
        classify_rebase(128, "1 .M N... 100644 100644 100644 abc def src/clean.rs\n",),
        RebaseOutcome::Fatal,
    );
}
