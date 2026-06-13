//! Tests for the shipper-runner pure helpers (EPIC #161 wave-bash port,
//! v2). The workspace's `arch-ban-inline-cfg-test-in-src.cypher` rule
//! (PR #295) forbids inline `#[cfg(test)] mod tests` blocks in `src/`,
//! so this is a separate test-crate file (mirrors
//! `ci_watcher_runner_test.rs`).
//!
//! Reviewer-claude v1 found one Blocker on credential leakage — the
//! `remote_url_does_not_contain_token`, `extraheader_argv_shape`, and
//! `tail_stderr_scrubs_token` cases below enforce the corrected
//! invariants so the regression cannot recur.

use agentry_role_runtime::shipper_runner::{
    build_pr_create_body, classify_pr_create, classify_pre_push_rebase, compose_pr_body,
    git_fetch_argv, git_push_argv, parse_pr_response, parse_shipper_payload, pre_push_rebase_argv,
    push_url_credential_free, scrub_token, split_target_repo, tail_stderr_scrubbed,
    PrCreateOutcome, PrCreateResponse, PrePushRebaseDecision, ShipperPayload, ShipperPayloadError,
};
use orchestrator_types::RedeployTarget;
use serde_json::json;

const FAKE_TOKEN: &str = "ghs_FAKE_TOKEN_abcdef0123456789";

#[test]
fn parse_shipper_payload_happy_path() {
    let bundle = json!({
        "brief": {
            "id": "brf_work_123_thing",
            "payload": {
                "target_repo": "yg/agentry",
                "base_branch": "develop",
                "pr_title": "feat: thing",
                "pr_body": "body text",
                "forge_host": "agency.lab:3000",
            },
        },
    });
    let p = parse_shipper_payload(&bundle).expect("payload parses");
    assert_eq!(
        p,
        ShipperPayload {
            brief_id: "brf_work_123_thing".into(),
            target_repo: "yg/agentry".into(),
            base_branch: "develop".into(),
            pr_title: "feat: thing".into(),
            pr_body: "body text".into(),
            forge_host: "agency.lab:3000".into(),
            redeploy_required: vec![],
        }
    );
}

#[test]
fn parse_shipper_payload_uses_defaults_for_optional_fields() {
    // forge_host is now a hard requirement (substrate gap #588 fence):
    // every other field still falls back to a sane default.
    let bundle = json!({
        "brief": {
            "id": "brf_x",
            "payload": {
                "forge_host": "agency.lab:3000",
            },
        },
    });
    let p = parse_shipper_payload(&bundle).expect("payload parses");
    assert_eq!(p.brief_id, "brf_x");
    assert_eq!(p.target_repo, "yg/agentry");
    assert_eq!(p.base_branch, "develop");
    assert_eq!(p.pr_title, "auto(brf_x)");
    assert_eq!(p.pr_body, "Agentry-produced PR. See brief trace stream.");
    assert_eq!(p.forge_host, "agency.lab:3000");
}

#[test]
fn parse_shipper_payload_missing_forge_host_is_hard_error() {
    // Fence for substrate gap #588: the daemon's spawner cascade guarantees
    // brief.payload.forge_host is populated. A bundle that arrives without
    // it MUST surface a structured error instead of silently falling back to
    // a placeholder hostname.
    let bundle = json!({
        "brief": {
            "id": "brf_y",
            "payload": {},
        },
    });
    assert_eq!(
        parse_shipper_payload(&bundle),
        Err(ShipperPayloadError::MissingForgeHost),
    );
}

#[test]
fn parse_shipper_payload_empty_forge_host_is_hard_error() {
    let bundle = json!({
        "brief": {
            "id": "brf_z",
            "payload": {
                "forge_host": "",
            },
        },
    });
    assert_eq!(
        parse_shipper_payload(&bundle),
        Err(ShipperPayloadError::MissingForgeHost),
    );
}

#[test]
fn shipper_payload_error_cause_slug_is_stable() {
    assert_eq!(
        ShipperPayloadError::MissingForgeHost.cause(),
        "forge_host_missing_in_bundle",
    );
}

#[test]
fn remote_url_does_not_contain_token() {
    // v1 BLOCKER regression test: the credential-free URL must never
    // embed `oauth2:TOKEN@` (or any other token-bearing form) so a git
    // push failure cannot echo the token in stderr.
    let url = push_url_credential_free("agency.lab:3000", "yg/agentry");
    assert_eq!(url, "https://agency.lab:3000/yg/agentry.git");
    assert!(
        !url.contains("oauth2:"),
        "remote URL must not contain `oauth2:` prefix: {url}"
    );
    assert!(
        !url.contains(FAKE_TOKEN),
        "remote URL must not contain the token: {url}"
    );
    assert!(
        !url.contains('@'),
        "remote URL must not contain `@` (no embedded user-info): {url}"
    );
}

#[test]
fn extraheader_argv_shape() {
    // The git argv vector must carry `-c http.extraheader=Authorization: token <T>`
    // entries (verbatim port of the bash heredoc's auth mechanism). The
    // URL argv entry must NOT contain `:TOKEN@` — the token lives in
    // argv via the extraheader, not in any URL.
    let url = push_url_credential_free("agency.lab:3000", "yg/agentry");
    let argv = git_push_argv(FAKE_TOKEN, &url, "auto/brf_test");

    let extraheader = format!("http.extraheader=Authorization: token {FAKE_TOKEN}");
    let mut found_extraheader = false;
    for window in argv.windows(2) {
        if window[0] == "-c" && window[1] == extraheader {
            found_extraheader = true;
        }
    }
    assert!(
        found_extraheader,
        "argv must contain `-c http.extraheader=Authorization: token <TOKEN>` pair: {argv:?}",
    );

    // URL argv entry: token MUST NOT be embedded.
    let url_entry = argv
        .iter()
        .find(|s| s.starts_with("https://"))
        .expect("argv must include the push URL");
    assert!(
        !url_entry.contains(&format!(":{FAKE_TOKEN}@")),
        "URL argv entry must not embed the token: {url_entry}",
    );
    assert!(
        !url_entry.contains(FAKE_TOKEN),
        "URL argv entry must not contain the token at all: {url_entry}",
    );

    // Refspec + force-with-lease shape (from brief).
    assert!(argv.iter().any(|s| s == "HEAD:auto/brf_test"));
    assert!(argv.iter().any(|s| s == "--force-with-lease"));
    assert!(argv.iter().any(|s| s == "push"));
}

#[test]
fn git_push_argv_uses_origin_for_canonical_caller() {
    // Regression test for #1117: --force-with-lease requires the named-remote
    // form ("origin") so git can resolve refs/remotes/origin/<branch> for the
    // lease ref lookup. A raw URL as the push target breaks the lease check.
    let argv = git_push_argv(FAKE_TOKEN, "origin", "auto/brf_test");

    // (a) "origin" appears as a positional entry (not buried in a -c option).
    assert!(
        argv.iter().any(|s| s == "origin"),
        "argv must contain 'origin' as a positional entry: {argv:?}",
    );

    // (b) The refspec is present.
    assert!(
        argv.iter().any(|s| s == "HEAD:auto/brf_test"),
        "argv must contain 'HEAD:auto/brf_test': {argv:?}",
    );

    // (c) --force-with-lease is present.
    assert!(
        argv.iter().any(|s| s == "--force-with-lease"),
        "argv must contain '--force-with-lease': {argv:?}",
    );

    // (d) The extraheader -c pair is present.
    let extraheader = format!("http.extraheader=Authorization: token {FAKE_TOKEN}");
    let mut found_extraheader = false;
    for window in argv.windows(2) {
        if window[0] == "-c" && window[1] == extraheader {
            found_extraheader = true;
        }
    }
    assert!(
        found_extraheader,
        "argv must contain `-c http.extraheader=Authorization: token <TOKEN>` pair: {argv:?}",
    );
}

#[test]
fn tail_stderr_scrubs_token() {
    // Belt-and-suspenders: even if a stderr capture somehow contains
    // the token (env-var echo, future code drift, third-party tool
    // output), it must be redacted before the bytes hit any emitted
    // event.
    let stderr = format!(
        "fatal: unable to access 'https://oauth2:{FAKE_TOKEN}@agency.lab:3000/yg/agentry.git/': SSL error",
    );
    let scrubbed = tail_stderr_scrubbed(stderr.as_bytes(), 4096, FAKE_TOKEN);
    assert!(
        !scrubbed.contains(FAKE_TOKEN),
        "scrubbed stderr must not contain the token: {scrubbed}",
    );
    assert!(
        scrubbed.contains("[REDACTED]"),
        "scrubbed stderr must contain the redaction marker: {scrubbed}",
    );
}

#[test]
fn scrub_token_no_op_when_token_empty() {
    assert_eq!(scrub_token("any text", ""), "any text");
}

#[test]
fn scrub_token_replaces_all_occurrences() {
    let s = format!("{FAKE_TOKEN} and again {FAKE_TOKEN}");
    let scrubbed = scrub_token(&s, FAKE_TOKEN);
    assert_eq!(scrubbed, "[REDACTED] and again [REDACTED]");
}

#[test]
fn split_target_repo_parses_owner_and_repo() {
    let (owner, repo) = split_target_repo("yg/agentry");
    assert_eq!(owner, "yg");
    assert_eq!(repo, "agentry");
}

#[test]
fn build_pr_create_body_shape() {
    let body = build_pr_create_body("title", "body", "auto/brf_x", "develop");
    assert_eq!(body["title"], json!("title"));
    assert_eq!(body["body"], json!("body"));
    assert_eq!(body["head"], json!("auto/brf_x"));
    assert_eq!(body["base"], json!("develop"));
}

#[test]
fn parse_pr_response_happy_path() {
    let resp = json!({
        "html_url": "https://agency.lab:3000/yg/agentry/pulls/42",
        "number": 42,
    });
    assert_eq!(
        parse_pr_response(&resp),
        Some(PrCreateResponse {
            pr_number: 42,
            pr_url: "https://agency.lab:3000/yg/agentry/pulls/42".into(),
        }),
    );
}

#[test]
fn parse_pr_response_returns_none_on_missing_html_url() {
    // Bash check: `[ -z "$pr_url" ] || [ "$pr_url" = "null" ]` → failed.
    let resp = json!({"number": 42});
    assert_eq!(parse_pr_response(&resp), None);
}

#[test]
fn parse_pr_response_returns_none_on_empty_html_url() {
    let resp = json!({"html_url": "", "number": 42});
    assert_eq!(parse_pr_response(&resp), None);
}

#[test]
fn parse_pr_response_defaults_number_to_zero() {
    let resp = json!({"html_url": "https://x/y/pulls/1"});
    let parsed = parse_pr_response(&resp).expect("html_url present");
    assert_eq!(parsed.pr_number, 0);
}

#[test]
fn pre_push_fetch_argv_uses_extraheader() {
    // Pre-push fetch uses the same `-c http.extraheader=Authorization: token <T>`
    // mechanism as push — token NEVER in the URL. Closes the same v1
    // BLOCKER class for the new fetch step.
    let url = push_url_credential_free("agency.lab:3000", "yg/agentry");
    let argv = git_fetch_argv(FAKE_TOKEN, &url, "develop");

    let extraheader = format!("http.extraheader=Authorization: token {FAKE_TOKEN}");
    let mut found_extraheader = false;
    for window in argv.windows(2) {
        if window[0] == "-c" && window[1] == extraheader {
            found_extraheader = true;
        }
    }
    assert!(
        found_extraheader,
        "fetch argv must contain `-c http.extraheader=Authorization: token <TOKEN>` pair: {argv:?}",
    );

    let url_entry = argv
        .iter()
        .find(|s| s.starts_with("https://"))
        .expect("argv must include the fetch URL");
    assert_eq!(url_entry, "https://agency.lab:3000/yg/agentry.git");
    assert!(
        !url_entry.contains(FAKE_TOKEN),
        "fetch URL argv entry must not contain the token: {url_entry}",
    );
    assert!(
        !url_entry.contains('@'),
        "fetch URL argv entry must not contain `@`: {url_entry}",
    );

    assert!(argv.iter().any(|s| s == "fetch"));
    assert!(argv.iter().any(|s| s == "develop"));
}

#[test]
fn pre_push_rebase_conflict_emits_done_failed() {
    // Non-zero rebase exit + porcelain output with unmerged paths must
    // route to AbortConflict — the runner translates that into
    // emit_done(Failed) and skips the push step. Test asserts the
    // classifier behaviour the runner depends on.
    let porcelain = "UU crates/agentry-role-runtime/src/bin/shipper_runner.rs\n";
    let decision = classify_pre_push_rebase(1, porcelain);
    assert_eq!(decision, PrePushRebaseDecision::AbortConflict);
    assert_ne!(decision, PrePushRebaseDecision::Proceed);
}

#[test]
fn pre_push_clean_rebase_proceeds_to_push() {
    // Rebase exit 0 with empty porcelain -> Proceed (push step is reached).
    let decision = classify_pre_push_rebase(0, "");
    assert_eq!(decision, PrePushRebaseDecision::Proceed);
}

#[test]
fn pre_push_rebase_argv_carries_autostash() {
    // Regression fence for #1597/#1598: the shipper workspace is routinely
    // dirtied by uncommitted artifacts, so the pre-push rebase MUST pass
    // --autostash or it aborts Fatal and fails the whole brief at the ship
    // step. The argv must rebase onto FETCH_HEAD (the just-fetched base).
    let argv = pre_push_rebase_argv();
    assert_eq!(argv.first().map(String::as_str), Some("rebase"));
    assert!(
        argv.iter().any(|a| a == "--autostash"),
        "pre-push rebase argv must carry --autostash, got {argv:?}"
    );
    assert!(
        argv.iter().any(|a| a == "FETCH_HEAD"),
        "pre-push rebase must target FETCH_HEAD, got {argv:?}"
    );
}

#[test]
fn compose_pr_body_empty_redeploy_returns_unchanged() {
    assert_eq!(compose_pr_body("hello body", &[]), "hello body");
}

#[test]
fn compose_pr_body_single_daemon_appends_block() {
    let composed = compose_pr_body("orig", &[RedeployTarget::Daemon]);
    assert!(
        composed.ends_with(
            "\n- `daemon`\n\nRun `captain redeploy --target <target>` (or `--target all`) to rebuild."
        ),
        "composed body must end with the daemon bullet + closing instruction: {composed}",
    );
    assert!(
        composed.contains("\n\n## Redeploy required"),
        "composed body must contain the heading after a blank-line separator: {composed}",
    );
}

#[test]
fn compose_pr_body_multiple_targets_lists_all_in_order() {
    let composed = compose_pr_body(
        "orig",
        &[
            RedeployTarget::Daemon,
            RedeployTarget::OrchestratorCli,
            RedeployTarget::CaptainCli,
        ],
    );
    let daemon_idx = composed.find("- `daemon`").expect("daemon bullet present");
    let orch_idx = composed
        .find("- `orchestrator-cli`")
        .expect("orchestrator-cli bullet present");
    let cap_idx = composed
        .find("- `captain-cli`")
        .expect("captain-cli bullet present");
    assert!(
        daemon_idx < orch_idx && orch_idx < cap_idx,
        "bullets must appear in input order daemon < orchestrator-cli < captain-cli: {composed}",
    );
}

#[test]
fn compose_pr_body_role_runner_emits_kebab_bullet() {
    let composed = compose_pr_body("orig", &[RedeployTarget::RoleRunner]);
    assert!(
        composed.contains("- `role-runner`"),
        "RoleRunner must render as kebab 'role-runner' in PR body: {composed}",
    );
}

#[test]
fn parse_shipper_payload_extracts_redeploy_required_from_top_level_brief() {
    let bundle = json!({
        "brief": {
            "id": "brf_redep",
            "redeploy_required": ["daemon"],
            "payload": {
                "target_repo": "yg/agentry",
                "base_branch": "develop",
                "pr_title": "feat: thing",
                "pr_body": "body",
                "forge_host": "agency.lab:3000",
            },
        },
    });
    let p = parse_shipper_payload(&bundle).expect("payload parses");
    assert_eq!(p.redeploy_required, vec![RedeployTarget::Daemon]);
}

#[test]
fn parse_shipper_payload_defaults_redeploy_required_to_empty_when_absent() {
    let bundle = json!({
        "brief": {
            "id": "brf_no_redep",
            "payload": {
                "target_repo": "yg/agentry",
                "base_branch": "develop",
                "pr_title": "feat: thing",
                "pr_body": "body",
                "forge_host": "agency.lab:3000",
            },
        },
    });
    let p = parse_shipper_payload(&bundle).expect("payload parses");
    assert!(
        p.redeploy_required.is_empty(),
        "redeploy_required must default to empty when absent: {:?}",
        p.redeploy_required,
    );
}

// ── PrCreateOutcome / classify_pr_create regression pins (#1899) ──────────

/// A 201 POST response yields Created with the PR identity from the body.
#[test]
fn classify_pr_create_created_on_201() {
    let post_body = json!({
        "html_url": "https://agency.lab:3000/yg/agentry/pulls/99",
        "number": 99,
    });
    let outcome = classify_pr_create(201, &post_body, None);
    assert_eq!(
        outcome,
        PrCreateOutcome::Created(PrCreateResponse {
            pr_number: 99,
            pr_url: "https://agency.lab:3000/yg/agentry/pulls/99".into(),
        }),
        "201 POST must yield Created with the parsed PR identity",
    );
}

/// A 409 with an open existing PR yields AdoptedExisting — the 409 path
/// must NEVER produce a Failed verdict (the brf_work_1863 scar: a
/// converged, green, subsequently-merged brief was verdicted
/// acceptance_failed because the re-ship leg 409'd on its existing open PR).
#[test]
fn classify_pr_create_adopted_existing_on_409_with_open_pr() {
    let post_body = json!({"message": "pull request already exists for these targets"});
    let existing_open = json!({
        "html_url": "https://agency.lab:3000/yg/agentry/pulls/42",
        "number": 42,
        "state": "open",
        "merged": false,
    });
    let outcome = classify_pr_create(409, &post_body, Some(&existing_open));
    assert_eq!(
        outcome,
        PrCreateOutcome::AdoptedExisting(PrCreateResponse {
            pr_number: 42,
            pr_url: "https://agency.lab:3000/yg/agentry/pulls/42".into(),
        }),
        "409 + open existing PR must yield AdoptedExisting (never Failed): \
         the re-ship leg must adopt the existing PR, not die on the forge 409",
    );
    // Explicit assertion that this is not a failure variant — the scar regression guard.
    assert!(
        !matches!(outcome, PrCreateOutcome::RejectedClosed { .. }),
        "409 with an open existing PR must never produce RejectedClosed",
    );
}

/// A 409 with a merged (closed) existing PR yields AlreadyMerged — work is
/// already on the base branch, leg verdicts Shipped.
#[test]
fn classify_pr_create_already_merged_on_409_with_merged_pr() {
    let post_body = json!({"message": "pull request already exists for these targets"});
    let existing_merged = json!({
        "html_url": "https://agency.lab:3000/yg/agentry/pulls/7",
        "number": 7,
        "state": "closed",
        "merged": true,
    });
    let outcome = classify_pr_create(409, &post_body, Some(&existing_merged));
    assert_eq!(
        outcome,
        PrCreateOutcome::AlreadyMerged(PrCreateResponse {
            pr_number: 7,
            pr_url: "https://agency.lab:3000/yg/agentry/pulls/7".into(),
        }),
        "409 + merged existing PR must yield AlreadyMerged",
    );
}

/// A 409 with a closed-unmerged existing PR yields RejectedClosed — the
/// only variant that routes to Failed.
#[test]
fn classify_pr_create_rejected_closed_on_409_with_closed_unmerged_pr() {
    let post_body = json!({"message": "pull request already exists for these targets"});
    let existing_closed = json!({
        "html_url": "https://agency.lab:3000/yg/agentry/pulls/3",
        "number": 3,
        "state": "closed",
        "merged": false,
        "merged_at": null,
    });
    let outcome = classify_pr_create(409, &post_body, Some(&existing_closed));
    assert!(
        matches!(outcome, PrCreateOutcome::RejectedClosed { .. }),
        "409 + closed-unmerged existing PR must yield RejectedClosed, got {outcome:?}",
    );
}

/// AdoptedExisting carries the EXISTING PR's number in the handoff — the
/// critical regression pin: adoption must forward the existing PR's identity,
/// not a zero or a synthesised placeholder.
#[test]
fn classify_pr_create_adopted_existing_carries_existing_pr_number() {
    let post_body = json!({"message": "pull request already exists for these targets"});
    let existing_open = json!({
        "html_url": "https://agency.lab:3000/yg/agentry/pulls/55",
        "number": 55,
        "state": "open",
        "merged": false,
    });
    let outcome = classify_pr_create(409, &post_body, Some(&existing_open));
    match outcome {
        PrCreateOutcome::AdoptedExisting(pr) => {
            assert_eq!(
                pr.pr_number, 55,
                "AdoptedExisting must carry the EXISTING PR's number (55), not a synthesised value",
            );
            assert_eq!(
                pr.pr_url, "https://agency.lab:3000/yg/agentry/pulls/55",
                "AdoptedExisting must carry the EXISTING PR's URL",
            );
        }
        other => panic!("expected AdoptedExisting, got {other:?}"),
    }
}
