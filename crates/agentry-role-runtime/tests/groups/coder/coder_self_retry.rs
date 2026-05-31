//! Unit tests for `CoderSelfRetry::run_acceptance` and `::run_self_review`.
//!
//! Each test constructs a `StubCoderIo` with programmable per-attempt
//! failure/success, runs the relevant `CoderSelfRetry` method, and asserts
//! on the recorded call sequence and return value.

use agentry_role_runtime::bundle::{parse_brief_context, BriefContext};
use agentry_role_runtime::coder_self_retry::{
    is_cosmetic_lint_dominated, CoderIo, CoderSelfRetry, COSMETIC_LINT_BONUS,
};
use agentry_role_runtime::git_diff::CommitDisagreementOutcome;
use serde_json::json;

// ---------------------------------------------------------------------------
// Stub IO adapter
// ---------------------------------------------------------------------------

struct StubCoderIo {
    /// Acceptance results popped in order (front = next call).
    acceptance_results: std::collections::VecDeque<Result<(), Vec<u8>>>,
    /// stream_claude calls recorded as (brief_id, tag, prompt).
    stream_calls: Vec<(String, String, String)>,
    /// Optional stream_claude replies popped in order (None = soft-fail).
    stream_replies: std::collections::VecDeque<Option<String>>,
    stage_calls: u32,
    fmt_calls: u32,
    /// Commit results popped in order.
    commit_results: std::collections::VecDeque<Result<CommitDisagreementOutcome, String>>,
    commit_calls: u32,
    push_calls: u32,
}

impl StubCoderIo {
    fn new() -> Self {
        Self {
            acceptance_results: Default::default(),
            stream_calls: Vec::new(),
            stream_replies: Default::default(),
            stage_calls: 0,
            fmt_calls: 0,
            commit_results: Default::default(),
            commit_calls: 0,
            push_calls: 0,
        }
    }

    fn push_acceptance(&mut self, r: Result<(), Vec<u8>>) {
        self.acceptance_results.push_back(r);
    }

    fn push_stream_reply(&mut self, reply: Option<String>) {
        self.stream_replies.push_back(reply);
    }

    fn push_commit_result(&mut self, r: Result<CommitDisagreementOutcome, String>) {
        self.commit_results.push_back(r);
    }
}

impl CoderIo for StubCoderIo {
    fn run_acceptance(&mut self, _cmd: &str) -> Result<(), Vec<u8>> {
        self.acceptance_results.pop_front().unwrap_or(Ok(()))
    }

    fn stage_all(&mut self) -> std::io::Result<()> {
        self.stage_calls += 1;
        Ok(())
    }

    fn diff_staged_against_base(&mut self, _base_branch: &str) -> String {
        String::new()
    }

    fn stream_claude(&mut self, brief_id: &str, tag: &str, prompt: &str) -> Option<String> {
        self.stream_calls
            .push((brief_id.to_string(), tag.to_string(), prompt.to_string()));
        self.stream_replies.pop_front().unwrap_or(None)
    }

    fn diff_working_tree_head(&mut self) -> String {
        String::new()
    }

    fn fmt_all(&mut self) {
        self.fmt_calls += 1;
    }

    fn commit_disagreement(
        &mut self,
        _brief_id: &str,
        _issue_title: &str,
    ) -> Result<CommitDisagreementOutcome, String> {
        self.commit_calls += 1;
        self.commit_results
            .pop_front()
            .unwrap_or(Ok(CommitDisagreementOutcome::NothingStaged))
    }

    fn push_disagreement(&mut self, _brief_id: &str) -> Result<(), String> {
        self.push_calls += 1;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Helper
// ---------------------------------------------------------------------------

fn stub_ctx() -> BriefContext {
    let bundle = json!({
        "brief": {
            "id": "brf_test",
            "payload": {
                "base_branch": "develop",
                "issue_title": "test issue",
                "issue_body": "UPDATE foo.rs:1",
                "acceptance": "true"
            },
            "topology": { "name": "agentry-self-host-v0" }
        }
    });
    parse_brief_context(&bundle)
}

/// JSON reply representing one unapplied bare verb (triggers BareFailure path).
fn unapplied_json() -> String {
    r#"{"all_applied":false,"unapplied":[{"verb":"UPDATE foo.rs:1","applied_form":"","rationale":""}]}"#
        .to_string()
}

// ---------------------------------------------------------------------------
// Test 1: 1 attempt → success (acceptance passes on first try)
// ---------------------------------------------------------------------------

#[test]
fn acceptance_succeeds_on_first_attempt() {
    let mut io = StubCoderIo::new();
    io.push_acceptance(Ok(()));

    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_acceptance(&ctx, &mut io);

    assert!(result.is_ok(), "expected Ok on first-attempt success");
    assert!(io.stream_calls.is_empty(), "no retry stream call expected");
    assert_eq!(io.fmt_calls, 0, "no fmt on success path");
}

// ---------------------------------------------------------------------------
// Test 2: 2 attempts → success on retry
// ---------------------------------------------------------------------------

#[test]
fn acceptance_succeeds_on_second_attempt() {
    let mut io = StubCoderIo::new();
    io.push_acceptance(Err(b"compile error".to_vec()));
    io.push_acceptance(Ok(()));
    // claude reply for the retry prompt (result discarded by the retry loop)
    io.push_stream_reply(Some("fix applied".to_string()));

    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_acceptance(&ctx, &mut io);

    assert!(result.is_ok(), "expected Ok after one retry");
    assert_eq!(io.stream_calls.len(), 1, "one retry stream call expected");
    assert!(
        io.stream_calls[0].1.starts_with(".coder-retry-ac-"),
        "retry tag should start with .coder-retry-ac-, got: {}",
        io.stream_calls[0].1
    );
    assert_eq!(io.fmt_calls, 1, "fmt runs once after the retry fix");
}

// ---------------------------------------------------------------------------
// Test 3: max attempts exhausted → acceptance_failed_after_retries
// ---------------------------------------------------------------------------

#[test]
fn acceptance_exhausts_retries() {
    let mut io = StubCoderIo::new();
    // max_attempts=2 → initial call + 2 retries = 3 acceptance calls total.
    for _ in 0..3 {
        io.push_acceptance(Err(b"persistent fail".to_vec()));
    }
    // claude replies for the 2 retry prompts (soft-fail is fine)
    io.push_stream_reply(None);
    io.push_stream_reply(None);

    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_acceptance(&ctx, &mut io);

    assert!(result.is_err(), "expected Err after retries exhausted");
    assert_eq!(
        io.stream_calls.len(),
        2,
        "two retry stream calls (one per retry round)"
    );
    assert_eq!(io.fmt_calls, 2, "fmt runs after each retry fix attempt");
}

// ---------------------------------------------------------------------------
// Test 4: self-review unapplied → retry-tagged stream emission
// ---------------------------------------------------------------------------

#[test]
fn self_review_unapplied_emits_retry_stream() {
    let mut io = StubCoderIo::new();
    // Iter 1: self-review finds unapplied verbs (BareFailure)
    io.push_stream_reply(Some(unapplied_json()));
    // Retry stream call with .coder-retry-sr-1 tag
    io.push_stream_reply(Some("fix applied".to_string()));
    // Iter 2: self-review soft-fails → proceed as all_applied
    io.push_stream_reply(None);

    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_self_review(&ctx, "", &mut io);

    assert!(
        result.is_ok(),
        "expected Ok (soft-fail on second review attempt)"
    );

    let retry_tags: Vec<&str> = io
        .stream_calls
        .iter()
        .map(|(_, tag, _)| tag.as_str())
        .collect();

    assert!(
        retry_tags.iter().any(|t| t.starts_with(".coder-retry-sr-")),
        "expected at least one .coder-retry-sr-N tag; got: {retry_tags:?}"
    );
    assert_eq!(
        io.stage_calls, 1,
        "stage_all called once during the retry round"
    );
}

// ---------------------------------------------------------------------------
// Test 5: self-review Disagreement → Err(()) + commit_disagreement called
// ---------------------------------------------------------------------------

/// JSON reply where EVERY unapplied verb has both `applied_form` AND
/// `rationale` non-empty — triggers `SelfReviewClassification::Disagreement`.
fn disagreement_json() -> String {
    r#"{"all_applied":false,"unapplied":[{"verb":"UPDATE foo.rs:1","applied_form":"used different approach","rationale":"spec was ambiguous"}]}"#
        .to_string()
}

#[test]
fn self_review_disagreement_returns_err() {
    let mut io = StubCoderIo::new();
    // Self-review returns a deliberate-disagreement reply.
    io.push_stream_reply(Some(disagreement_json()));
    // Commit returns Committed — push_disagreement should be called once.
    io.push_commit_result(Ok(CommitDisagreementOutcome::Committed("abc123".into())));

    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_self_review(&ctx, "", &mut io);

    assert!(result.is_err(), "expected Err on disagreement path");
    assert_eq!(
        io.commit_calls, 1,
        "commit_disagreement should be called once"
    );
    assert_eq!(
        io.push_calls, 1,
        "push_disagreement should be called once after commit"
    );
}

// ---------------------------------------------------------------------------
// Cosmetic-lint bonus (#1255): a failure dominated by polish-only clippy
// lints (pedantic, nursery, doc-markdown, lifetime elision, etc.) grants
// +COSMETIC_LINT_BONUS extra retry attempts beyond DEFAULT_MAX_ATTEMPTS.
// The bonus is capped — it cannot allow infinite loops.
//
// Bug context: brf_work_gsr_102_verb_anchoring_v{1,2,3} in graph-specs-rust
// exhausted the 2-attempt budget while spinning on pedantic+nursery clippy
// storms (cosmetic lints the coder kept partially fixing). The agentry-side
// mitigation is tier-aware retries: detect a cosmetic-dominated failure
// shape and grant the coder enough budget to converge.
// ---------------------------------------------------------------------------

/// Synthetic clippy stderr dominated by cosmetic-class lints.
fn cosmetic_clippy_output() -> Vec<u8> {
    b"warning: this lifetime can be elided\n  --> src/lib.rs:10:5\n   = note: `#[warn(clippy::needless_lifetimes)]` on by default\n\
      warning: item in documentation is missing backticks\n  --> src/lib.rs:20:1\n   = note: `#[warn(clippy::doc_markdown)]` on by default\n\
      warning: redundant closure\n  --> src/lib.rs:30:9\n   = note: `#[warn(clippy::redundant_closure_for_method_calls)]` on by default\n\
      warning: useless conversion\n  --> src/lib.rs:40:9\n   = note: `#[warn(clippy::pedantic)]` on by default\n\
      error: aborting due to 4 previous errors\n".to_vec()
}

/// Synthetic clippy stderr dominated by a real correctness error (not cosmetic).
fn correctness_clippy_output() -> Vec<u8> {
    b"error[E0599]: no method named `foo` found for struct `Bar`\n  --> src/lib.rs:10:5\n\
      error[E0277]: the trait bound `X: Y` is not satisfied\n  --> src/lib.rs:20:5\n\
      error: aborting due to 2 previous errors\n"
        .to_vec()
}

#[test]
fn cosmetic_lint_detection_pure_fn() {
    assert!(
        is_cosmetic_lint_dominated(&String::from_utf8_lossy(&cosmetic_clippy_output())),
        "all-cosmetic clippy output must be classified as cosmetic-dominated"
    );
    assert!(
        !is_cosmetic_lint_dominated(&String::from_utf8_lossy(&correctness_clippy_output())),
        "compile-error output must NOT be classified as cosmetic-dominated"
    );
    assert!(
        !is_cosmetic_lint_dominated(""),
        "empty output is not cosmetic-dominated (vacuous)"
    );
}

#[test]
fn acceptance_grants_bonus_retries_on_cosmetic_failure() {
    let mut io = StubCoderIo::new();
    // Cosmetic-dominated failure on every attempt.
    // DEFAULT_MAX_ATTEMPTS=2 + COSMETIC_LINT_BONUS extra retries.
    // Total acceptance calls = 1 (initial) + 2 + COSMETIC_LINT_BONUS retries.
    let total_attempts = 1 + CoderSelfRetry::DEFAULT_MAX_ATTEMPTS + COSMETIC_LINT_BONUS;
    for _ in 0..total_attempts {
        io.push_acceptance(Err(cosmetic_clippy_output()));
    }
    for _ in 0..(CoderSelfRetry::DEFAULT_MAX_ATTEMPTS + COSMETIC_LINT_BONUS) {
        io.push_stream_reply(None);
    }

    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_acceptance(&ctx, &mut io);

    assert!(
        result.is_err(),
        "expected Err after extended cosmetic retries also exhaust"
    );
    assert_eq!(
        io.stream_calls.len() as u32,
        CoderSelfRetry::DEFAULT_MAX_ATTEMPTS + COSMETIC_LINT_BONUS,
        "cosmetic path must grant {} extra retries on top of the {} default",
        COSMETIC_LINT_BONUS,
        CoderSelfRetry::DEFAULT_MAX_ATTEMPTS
    );
}

#[test]
fn acceptance_does_not_grant_bonus_on_correctness_failure() {
    let mut io = StubCoderIo::new();
    // Non-cosmetic failure: budget stays at DEFAULT_MAX_ATTEMPTS.
    for _ in 0..(1 + CoderSelfRetry::DEFAULT_MAX_ATTEMPTS) {
        io.push_acceptance(Err(correctness_clippy_output()));
    }
    for _ in 0..CoderSelfRetry::DEFAULT_MAX_ATTEMPTS {
        io.push_stream_reply(None);
    }

    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_acceptance(&ctx, &mut io);

    assert!(
        result.is_err(),
        "expected Err after default-budget retries exhaust"
    );
    assert_eq!(
        io.stream_calls.len() as u32,
        CoderSelfRetry::DEFAULT_MAX_ATTEMPTS,
        "correctness path must NOT grant bonus; budget stays at default"
    );
}

// Bounds on COSMETIC_LINT_BONUS (1..=8) are now compile-time const asserts
// in src/coder_self_retry.rs — they fire on every build, not only on test
// compilation, so no runtime test is needed here.

#[test]
fn acceptance_zero_max_attempts_opts_out_of_cosmetic_bonus() {
    // A caller that constructs CoderSelfRetry { max_attempts: 0 } has
    // explicitly opted out of all retries. The cosmetic-lint bonus MUST
    // NOT silently grant 3 free attempts in that mode — zero means zero.
    let mut io = StubCoderIo::new();
    // Single initial failure attempt; no retries should fire.
    io.push_acceptance(Err(cosmetic_clippy_output()));

    let zero_budget = CoderSelfRetry { max_attempts: 0 };
    let ctx = stub_ctx();
    let result = zero_budget.run_acceptance(&ctx, &mut io);

    assert!(
        result.is_err(),
        "expected immediate Err with max_attempts=0 (no retries permitted)"
    );
    assert_eq!(
        io.stream_calls.len(),
        0,
        "no stream_claude retry call must fire when max_attempts=0, even on cosmetic failure"
    );
    assert_eq!(
        io.acceptance_results.len(),
        0,
        "only the initial acceptance call must run; no retries consumed"
    );
}
