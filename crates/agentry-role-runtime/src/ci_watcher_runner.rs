//! Pure helpers for the `ci-watcher-runner` binary (EPIC #161 Wave 2 port
//! of `CI_WATCHER_AGENTRY_SCRIPT`). Extracted to a lib module so the
//! `tests/ci_watcher_runner_test.rs` test crate can exercise them — the
//! workspace's `arch-ban-inline-cfg-test-in-src.cypher` rule (PR #295)
//! forbids inline `#[cfg(test)] mod tests` blocks in `src/`.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

/// Read the brief's host workspace path from the startup `bundle` at
/// `/brief/payload/host_workspace`.
///
/// Parallel to the `forge_host` cascade: the spawner injects this value into
/// `/brief/payload` from `RunAgentCtx.workspace`'s `BriefWorkspace.host_path`
/// (see `orchestrator-runtime`'s `PodmanSpawner::run_agent`). The ci-watcher
/// reads it so a chain-trigger to pr-rebaser emits a host-resolvable
/// `next_brief_ref` instead of a hardcoded prefix (#761).
///
/// Returns `Ok(path)` when the pointer resolves to a non-empty string;
/// otherwise `Err("host_workspace_missing_in_bundle")`.
pub fn resolve_host_workspace(bundle: &Value) -> Result<String, String> {
    bundle
        .pointer("/brief/payload/host_workspace")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "host_workspace_missing_in_bundle".to_string())
}

/// Return the LAST message in `messages` whose `from` field equals
/// `"shipper-agentry"` OR `"pr-rebaser-agentry"`. Mirrors bash:
/// `[.team_context.messages[] | select(.from=="shipper-agentry")] | last`.
///
/// Also recognises `"pr-rebaser-agentry"` so the rebaser topology's
/// downstream watch leg can find the rebaser's handoff via the same
/// lookup, unmodified at the call site (agent_contract.md ## RebaseOutcome,
/// ## PrCreateResponse).
///
/// Returns `None` when neither sender is present.
pub fn find_shipper_message(messages: &[Value]) -> Option<&Value> {
    messages.iter().rfind(|m| {
        matches!(
            m.get("from").and_then(Value::as_str),
            Some("shipper-agentry") | Some("pr-rebaser-agentry")
        )
    })
}

/// Return `true` when the startup bundle carries a non-empty
/// `brief.parent_brief` field — the lineage signal that identifies a
/// chained-child brief. The ci-watcher uses this as the single-shot
/// rebaser discriminator: a watcher that is itself a child of a rebaser
/// brief MUST NOT chain-trigger another rebaser (agent_contract.md
/// ## RebaseOutcome, single-shot bound).
pub fn has_parent_brief(bundle: &Value) -> bool {
    bundle
        .pointer("/brief/parent_brief")
        .and_then(Value::as_str)
        .map(|s| !s.is_empty())
        .unwrap_or(false)
}

/// Return `true` when a commit-status entry is failing or errored.
/// Checks `status` first — the field the deployed Gitea emits on per-entry
/// objects (verified live 2026-06-11: entries have `status`, NOT `state`).
/// Falls back to `state` so entries in either schema are recognised.
fn is_failing_entry(s: &Value) -> bool {
    matches!(
        s.get("status")
            .or_else(|| s.get("state"))
            .and_then(Value::as_str),
        Some("failure") | Some("error")
    )
}

/// Return the `context` of the FIRST status entry whose conclusion field
/// (`status`, falling back to `state`) is `"failure"` or `"error"`.
///
/// The deployed Gitea emits `status` on per-entry objects; `state` is only
/// on the top-level combined object. Both fields are checked so entries in
/// either schema enumerate correctly.
///
/// Returns `None` on empty input or when no failing context is present.
pub fn first_failing_context(statuses: &[Value]) -> Option<String> {
    statuses
        .iter()
        .find(|s| is_failing_entry(s))
        .and_then(|s| s.get("context").and_then(Value::as_str).map(str::to_string))
}

/// Return EVERY failing context — same predicate as
/// [`first_failing_context`] but collected into a `Vec` in source order.
/// Entries without a `context` string are skipped. The rework coder needs
/// the full set because non-trivial CI configs run multiple parallel
/// checks and any one of them can be the actionable failure.
pub fn all_failing_contexts(statuses: &[Value]) -> Vec<String> {
    statuses
        .iter()
        .filter(|s| is_failing_entry(s))
        .filter_map(|s| s.get("context").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// Build the operator-facing `rework_needed` finding message for a red CI
/// poll (`state` is the overall commit-status state, `failing` the contexts
/// `all_failing_contexts` could read). When at least one failing context was
/// enumerable, name them. When NONE were (`failing` empty) — CI reported red
/// but no failing context was readable from the commit-status entries — say
/// so explicitly and point at where to look, instead of the opaque
/// `[(no context)]` that made the 2026-05-29 canary's red-CI finding
/// illegible.
///
/// Blank / whitespace-only contexts count as NOT enumerable: a failing
/// status carrying `context=""` would otherwise emit the near-opaque
/// `CI red on failing checks: []`, defeating the purpose of the split.
pub fn ci_red_finding_message(state: &str, failing: &[String]) -> String {
    let named: Vec<&str> = failing
        .iter()
        .map(|c| c.trim())
        .filter(|c| !c.is_empty())
        .collect();
    if named.is_empty() {
        format!(
            "CI red (state={state}) but no failing check context was enumerable from \
             the commit-status entries — entries carried no readable failing conclusion \
             in the 'status' or 'state' field, or errored before attaching a context; \
             inspect the PR's checks tab"
        )
    } else {
        format!("CI red on failing checks: [{}]", named.join(", "))
    }
}

/// Return a non-cryptographic jitter in `0..=9`, replacing bash's
/// `RANDOM % 10`. Used by the merge-retry backoff loop to avoid the
/// thundering-herd pattern when several CI-green children attempt to
/// merge concurrently.
pub fn rand_jitter() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.subsec_nanos() as u64) % 10)
        .unwrap_or(0)
}

/// Infrastructure failure signatures recognised by [`classify_ci_failure`].
/// Matched case-insensitively against the lowercased text of each failing
/// status's `description` and `context` fields. Conservative set: only
/// positive matches divert off the default [`CiFailureKind::Code`] path.
const INFRA_SIGNATURES: &[&str] = &[
    "no space left",
    "mold: disk full",
    "disk full",
    "could not create a temp dir",
    "runner offline",
    "runner cancelled",
    "runner canceled",
    "cancelled by system",
    "canceled by system",
    "system error",
];

/// The kind of a red CI result as classified by the ci-watcher before
/// routing. Realizes `specs/concepts/agent_contract.md ## CiFailureKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiFailureKind {
    /// The runner failed for infrastructure reasons unrelated to the code
    /// under review: disk full, offline, cancelled by the system, or a
    /// system error. Surfaced as `infra_blocker`; does NOT consume the
    /// rework budget (INV-InfraBlockerNoBump).
    Infrastructure,
    /// A genuine code failure: failing test, clippy, or build error. Routes
    /// to the coder as a budget-consuming rework — existing path unchanged.
    Code,
}

/// Classify a red CI result from the Gitea commit-status response.
/// Looks at `description` and `context` fields of each failing status
/// entry for a known infrastructure signature. Conservative: only a
/// positive signature match returns [`CiFailureKind::Infrastructure`];
/// unrecognised or ambiguous failures default to [`CiFailureKind::Code`]
/// so genuine code failures are never mis-surfaced as infrastructure.
pub fn classify_ci_failure(resp: &Value) -> CiFailureKind {
    let Some(statuses) = resp.get("statuses").and_then(Value::as_array) else {
        return CiFailureKind::Code;
    };

    let text: String = statuses
        .iter()
        .filter(|s| is_failing_entry(s))
        .flat_map(|s| {
            [
                s.get("description").and_then(Value::as_str).unwrap_or(""),
                s.get("context").and_then(Value::as_str).unwrap_or(""),
            ]
            .into_iter()
        })
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();

    if INFRA_SIGNATURES.iter().any(|sig| text.contains(sig)) {
        CiFailureKind::Infrastructure
    } else {
        CiFailureKind::Code
    }
}

/// Result of one merge-POST attempt as classified by the retry loop —
/// the variants the binary's `merge_with_retry` reacts to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttemptResult {
    /// `http_post` returned `(http_code, body)`.
    Ok(String, String),
    /// `http_post` failed before producing an HTTP code (curl spawn /
    /// non-zero exit). The string is the short error detail.
    Err(String),
}

/// Terminal verdict the retry loop reaches after exhausting attempts or
/// hitting a definitive code. The binary maps each variant to the
/// corresponding emit_* + emit_done call sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeRetryOutcome {
    /// Merge POST returned 200/204 on `attempt` (1-indexed) — emit Shipped.
    Merged { attempt: u32 },
    /// Merge POST returned a code outside `{200, 204, 405, 409}` on
    /// `attempt` — these are real errors pr-rebaser cannot fix, emit
    /// Failed.
    NonTransientFail {
        code: String,
        detail: String,
        attempt: u32,
    },
    /// Retry budget exhausted on persistent transient 405/409 (or curl
    /// spawn errors): the merge-POST race against develop advancing —
    /// chain-trigger pr-rebaser instead of emitting Failed.
    ExhaustedTransient { code: String, detail: String },
}

/// Drive the merge-POST retry loop using caller-supplied `do_post` and
/// `on_transient` closures, returning the terminal [`MergeRetryOutcome`].
/// Pure with respect to network and emit_* I/O so the test crate can
/// exercise it without mocking curl or stdout.
///
/// `do_post(attempt)` performs one HTTP attempt; `on_transient(attempt,
/// code, detail)` runs after a transient 405/409/spawn-error when more
/// attempts remain (the binary uses it for the per-iteration sleep +
/// emit_event). Neither closure is invoked after the loop reaches a
/// terminal classification.
/// Per-attempt classification used internally by [`run_merge_retry_loop`].
/// Splits the loop body's nested `match`/`if` chain into a flat decision
/// so the loop itself stays at nesting depth 2.
enum AttemptStep {
    /// Loop reaches a terminal verdict on this attempt — return it.
    Terminal(MergeRetryOutcome),
    /// Transient: invoke `on_transient` and continue to next attempt.
    Retry { code: String, detail: String },
    /// Transient on the FINAL attempt: exit the loop with these as
    /// `last_code` / `last_detail` for the ExhaustedTransient verdict.
    Exhausted { code: String, detail: String },
}

/// Wrap a `(code, detail)` pair as a transient step — `Retry` if the
/// budget allows another attempt, `Exhausted` otherwise.
fn transient_step(attempt: u32, max_retries: u32, code: String, detail: String) -> AttemptStep {
    if attempt < max_retries {
        AttemptStep::Retry { code, detail }
    } else {
        AttemptStep::Exhausted { code, detail }
    }
}

/// Classify one attempt result against the retry-budget rules.
/// Pulls all branching out of the loop body so [`run_merge_retry_loop`]
/// reads as a flat for-loop over a step machine.
fn classify_attempt(attempt: u32, max_retries: u32, result: AttemptResult) -> AttemptStep {
    let (code, detail) = match result {
        AttemptResult::Ok(code, detail) => (code, detail),
        AttemptResult::Err(e) => {
            return transient_step(attempt, max_retries, "(spawn-error)".to_string(), e);
        }
    };
    if code == "200" || code == "204" {
        return AttemptStep::Terminal(MergeRetryOutcome::Merged { attempt });
    }
    if code == "405" || code == "409" {
        return transient_step(attempt, max_retries, code, detail);
    }
    AttemptStep::Terminal(MergeRetryOutcome::NonTransientFail {
        code,
        detail,
        attempt,
    })
}

/// Terminal classification when the poll loop exhausts its budget without an
/// early termination. Distinguishes 'CI never observed success or failure'
/// (transient state at timeout — `last_state` was pending / unknown / empty)
/// from 'CI status endpoint was never reached' (no successful status GET ever
/// produced a state). Both are non-failures: the brief is `ReworkNeeded`
/// (retryable) rather than `Failed`, so a slow or briefly-unreachable CI
/// runner is not misreported as a real CI failure (#1212).
///
/// Pure helper; the binary calls this after the poll loop with the captured
/// `last_state`.
#[derive(Debug, PartialEq, Eq)]
pub enum PollExhaustOutcome {
    /// Last observed state was a transient (pending/unknown/empty) value —
    /// the CI runner is still working or queued; resubmit once it catches up.
    Pending,
    /// No successful status GET ever produced a state — the CI status
    /// endpoint itself was unreachable for the full poll window.
    Unreachable,
}

/// Classify the poll-loop exhaustion outcome from the last observed CI state.
/// `None` (no status GET ever succeeded) is `Unreachable`; any observed state
/// is `Pending` — `dispatch_ci_state` would have terminated the loop on a
/// real success/failure/error, so a surviving state at exhaust time is
/// transient by construction (most-conservative default).
#[must_use]
pub fn classify_poll_exhaust(last_state: Option<&str>) -> PollExhaustOutcome {
    match last_state {
        None => PollExhaustOutcome::Unreachable,
        // Any observed state — pending/unknown/"" or an unexpected value that
        // dispatch_ci_state would otherwise have terminated on — is transient
        // at exhaust time. Most-conservative default: Pending.
        Some(_) => PollExhaustOutcome::Pending,
    }
}

/// Drive the ci-watcher poll loop: call `poll(i)` for `i` in `1..=budget`.
/// `poll` returns `(terminated, observed_state)` — `terminated` is true when
/// the iteration already emitted a terminal `done` (PR closed/merged/rebased,
/// or CI reached a conclusion); `observed_state` is `Some(state)` on a real CI
/// status read and `None` on a transient HTTP error.
///
/// Returns `None` when a poll iteration terminated the loop (its terminal
/// `done` is already emitted); returns `Some(outcome)` when the budget is
/// exhausted without a conclusion — the caller emits the rework verdict.
///
/// The last *observed* state is accumulated with `state.or(last_state)` so a
/// transient-error iteration (`None`) does not downgrade a prior observation
/// (#1212 audit Bug B). Pure (the `poll` closure owns all I/O), so the loop's
/// accumulation + exhaustion classification are unit-testable without a forge.
pub fn drive_poll_loop<F>(budget: u32, mut poll: F) -> Option<PollExhaustOutcome>
where
    F: FnMut(u32) -> (bool, Option<String>),
{
    let mut last_state: Option<String> = None;
    for i in 1..=budget {
        let (terminated, state) = poll(i);
        last_state = state.or(last_state);
        if terminated {
            return None;
        }
    }
    Some(classify_poll_exhaust(last_state.as_deref()))
}

pub fn run_merge_retry_loop<F, S>(
    max_retries: u32,
    mut do_post: F,
    mut on_transient: S,
) -> MergeRetryOutcome
where
    F: FnMut(u32) -> AttemptResult,
    S: FnMut(u32, &str, &str),
{
    let mut last_code = String::new();
    let mut last_detail = String::new();
    for attempt in 1..=max_retries {
        match classify_attempt(attempt, max_retries, do_post(attempt)) {
            AttemptStep::Terminal(outcome) => return outcome,
            AttemptStep::Retry { code, detail } => {
                on_transient(attempt, &code, &detail);
            }
            AttemptStep::Exhausted { code, detail } => {
                last_code = code;
                last_detail = detail;
                break;
            }
        }
    }
    MergeRetryOutcome::ExhaustedTransient {
        code: last_code,
        detail: last_detail,
    }
}

/// Build the child brief JSON written by `chain_trigger_pr_rebaser`.
///
/// The `budget` field is intentionally absent: the daemon applies
/// `DEFAULT_WALL_CLOCK_SECONDS` (2400) when no budget is declared — the
/// correct two-boot-aware ceiling for a single-node rebaser topology that
/// carries no verifier tier. Hardcoding 600 s predates the budget-sizing
/// doctrine and has killed converging rebaser children twice
/// (brf_rebaser_brf_work_1820_fail_segment_capture_v1_pr1832 and
/// brf_rebaser brf_work_1786_complexity_w2_r7_v1 / PR #1798).
///
/// `submitted_at` is an RFC-3339 timestamp supplied by the caller so the
/// function is pure and testable without a wall-clock dependency.
pub fn build_rebaser_child_brief(
    brief_id: &str,
    pr_number: i64,
    pr_branch: &str,
    pr_base: &str,
    target_repo: &str,
    forge_host: &str,
    submitted_at: &str,
) -> Value {
    let rebaser_brief_id = format!("brf_rebaser_{brief_id}_pr{pr_number}");
    json!({
        "id": rebaser_brief_id,
        "project": Value::Null,
        "topology": {"name": "agentry-pr-rebaser-v0", "version": 1},
        "payload": {
            "target_repo": target_repo,
            "pr_number": pr_number,
            "branch": pr_branch,
            "base_branch": pr_base,
            "forge_host": forge_host,
        },
        "escalation": "autonomous",
        "parent_brief": brief_id,
        "submitted_by": format!("ci-watcher-agentry-{brief_id}"),
        "submitted_at": submitted_at,
    })
}
