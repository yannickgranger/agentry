//! Pure helpers for the `shipper-runner` binary (EPIC #161 Wave-bash port
//! of `SHIPPER_AGENTRY_SCRIPT`). Extracted to a lib module so the
//! `tests/shipper_runner_test.rs` test crate can exercise them — the
//! workspace's `arch-ban-inline-cfg-test-in-src.cypher` rule (PR #295)
//! forbids inline `#[cfg(test)] mod tests` blocks in `src/`.
//!
//! Security note (v1 reviewer Blocker): tokens never appear in URLs.
//! [`push_url_credential_free`] returns a token-free URL; auth is injected
//! via git's `-c http.extraheader` (see [`git_push_argv`]). On push
//! failure, [`tail_stderr_scrubbed`] redacts the token from any captured
//! stderr before it lands in an emitted event.

use serde_json::{json, Value};
use std::str::FromStr;

use orchestrator_types::{RedeployTarget, TargetRepo};

use crate::bundle::{pointer_str, pointer_str_or};
use crate::parse_util::tail_bytes;

/// Build the credential-free https URL for `git push` / `git fetch`.
///
/// Returns `https://<forge_host>/<target_repo>.git` with NO embedded
/// credentials (no `oauth2:TOKEN@` prefix, no `?token=` query). Auth is
/// passed to git via [`git_push_argv`]'s `-c http.extraheader` so the
/// token never lands in the URL — git's stderr cannot leak it back when
/// a push fails.
pub fn push_url_credential_free(forge_host: &str, target_repo: &str) -> String {
    match TargetRepo::from_str(target_repo) {
        Ok(parsed) => parsed.clone_url(forge_host),
        Err(_) => format!("https://{forge_host}/{target_repo}.git"),
    }
}

/// Build the argv for the authenticated `git push`.
///
/// Verbatim port of the bash heredoc's mechanism:
/// `git -c http.sslVerify=false -c http.extraheader="Authorization: token <T>"
///      push <push_url> HEAD:<branch> --force-with-lease`.
///
/// The token lives in the argv vector (via `-c http.extraheader=...`),
/// NEVER in the URL — even if git's stderr echoes the URL on failure,
/// the token is not in it.
///
/// **Canonical caller value for `push_url` is the literal string `"origin"`**,
/// not the credential-free HTTPS URL. `--force-with-lease` (without an
/// explicit `<refname>:<expect>` qualifier) resolves the expected remote ref
/// via `refs/remotes/<remote>/<branch>`. When the push target is a raw URL
/// git cannot associate the URL with a named remote's tracking ref, so the
/// lease check fails even though `refs/remotes/origin/<branch>` is current
/// (populated by the coder's earlier `git push -u origin`). Passing `"origin"`
/// lets git look up `refs/remotes/origin/<branch>` correctly and the lease
/// succeeds. The `push_url` parameter is kept (not renamed) so peer tests can
/// still pass a URL-style value to exercise the argv shape independently.
pub fn git_push_argv(token: &str, push_url: &str, branch: &str) -> Vec<String> {
    vec![
        "-c".to_string(),
        "http.sslVerify=false".to_string(),
        "-c".to_string(),
        format!("http.extraheader=Authorization: token {token}"),
        "push".to_string(),
        push_url.to_string(),
        format!("HEAD:{branch}"),
        "--force-with-lease".to_string(),
    ]
}

/// Build the argv for the authenticated pre-push `git fetch <base_branch>`.
///
/// Same auth mechanism as [`git_push_argv`]: token lives in
/// `-c http.extraheader=Authorization: token <T>`, NEVER in the URL.
/// `fetch_url` is the credential-free https URL produced by
/// [`push_url_credential_free`].
pub fn git_fetch_argv(token: &str, fetch_url: &str, base_branch: &str) -> Vec<String> {
    vec![
        "-c".to_string(),
        "http.sslVerify=false".to_string(),
        "-c".to_string(),
        format!("http.extraheader=Authorization: token {token}"),
        "fetch".to_string(),
        fetch_url.to_string(),
        base_branch.to_string(),
    ]
}

/// Build the argv for the pre-push `git rebase` onto the freshly fetched
/// base (`FETCH_HEAD`).
///
/// `--autostash` is load-bearing, not cosmetic. The shipper runs in the
/// post-coder brief workspace, which is routinely dirtied by uncommitted
/// artifacts the prior nodes wrote but did not commit (proofs, recon
/// scratch, formatter output). A plain `git rebase` aborts on a dirty index
/// with `error: cannot rebase: your index contains uncommitted changes`
/// (exit ≠ 0, no unmerged paths), which [`classify_pre_push_rebase`] reads
/// as [`PrePushRebaseDecision::AbortFatal`] — failing the entire brief at
/// the final ship step even though the *committed* work is sound (#1597 /
/// #1598). `--autostash` stashes the dirty worktree before rebasing and
/// restores it after, so only committed commits are rebased and pushed;
/// genuine commit-content divergence still surfaces as `AbortConflict`.
pub fn pre_push_rebase_argv() -> Vec<String> {
    vec![
        "rebase".to_string(),
        "--autostash".to_string(),
        "FETCH_HEAD".to_string(),
    ]
}

/// Decision the shipper-runner reaches for the pre-push rebase given the
/// rebase exit code and `git status --porcelain` output. `Proceed` only
/// when the rebase exited cleanly. `AbortConflict` covers the dominant
/// failure (non-zero exit + unmerged paths — coder branch diverged
/// unresolvably from the freshly fetched base). `AbortFatal` covers any
/// other non-zero exit (spawn failure inside git, missing FETCH_HEAD,
/// etc.) — distinct from conflict so the emitted cause is accurate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrePushRebaseDecision {
    Proceed,
    AbortConflict,
    AbortFatal,
}

/// Classify the pre-push rebase outcome from the rebase exit code and
/// `git status --porcelain` (v1) output.
///
/// `exit_code == 0` → [`PrePushRebaseDecision::Proceed`]. Non-zero with
/// any unmerged-path code in the porcelain output (`UU`, `AA`, `DD`,
/// `AU`, `UA`, `UD`, `DU`) → [`PrePushRebaseDecision::AbortConflict`].
/// Non-zero with no unmerged paths → [`PrePushRebaseDecision::AbortFatal`].
pub fn classify_pre_push_rebase(exit_code: i32, status_porcelain: &str) -> PrePushRebaseDecision {
    if exit_code == 0 {
        return PrePushRebaseDecision::Proceed;
    }
    if porcelain_v1_has_unmerged(status_porcelain) {
        PrePushRebaseDecision::AbortConflict
    } else {
        PrePushRebaseDecision::AbortFatal
    }
}

fn porcelain_v1_has_unmerged(status_porcelain: &str) -> bool {
    status_porcelain.lines().any(|line| {
        let bytes = line.as_bytes();
        if bytes.len() < 2 {
            return false;
        }
        matches!(
            &bytes[..2],
            b"DD" | b"AU" | b"UD" | b"UA" | b"DU" | b"AA" | b"UU"
        )
    })
}

/// Replace every occurrence of `token` in `text` with `[REDACTED]`.
/// No-op when `token` is empty.
///
/// Belt-and-suspenders defence: even though [`git_push_argv`] keeps the
/// token out of every URL it builds, this scrub guards against any
/// unexpected leak path (env-var echo, future code drift, third-party
/// tool output).
pub fn scrub_token(text: &str, token: &str) -> String {
    if token.is_empty() {
        return text.to_string();
    }
    text.replace(token, "[REDACTED]")
}

/// Last `n` bytes of `buf` as a lossy UTF-8 string with `token` scrubbed
/// to `[REDACTED]`. Use this on any captured stderr (push, fetch, etc.)
/// before including it in an emitted event payload.
pub fn tail_stderr_scrubbed(buf: &[u8], n: usize, token: &str) -> String {
    let tailed = tail_bytes(buf, n);
    scrub_token(&tailed, token)
}

/// Build the JSON body for the forge `POST /repos/.../pulls` call.
/// Mirrors bash:
/// ```sh
/// jq -n --arg t "$pr_title" --arg b "$pr_body" --arg h "$branch" --arg base "$base_branch" \
///     '{title:$t,body:$b,head:$h,base:$base}'
/// ```
pub fn build_pr_create_body(title: &str, body: &str, head: &str, base: &str) -> Value {
    json!({
        "title": title,
        "body": body,
        "head": head,
        "base": base,
    })
}

/// Append a `## Redeploy required` block to the PR body when the brief
/// carries any redeploy targets. Closes the F8 visibility loop on the
/// shipper side: an operator scanning merged PRs sees the cue without
/// inspecting the brief JSON.
///
/// Returns `payload_body` unchanged when `redeploy_required` is empty.
/// When non-empty, appends a `## Redeploy required` heading, a
/// human-readable sentence, one bullet per target in input order
/// (kebab-case names), and a closing instruction referencing the
/// `captain redeploy` CLI.
pub fn compose_pr_body(payload_body: &str, redeploy_required: &[RedeployTarget]) -> String {
    if redeploy_required.is_empty() {
        return payload_body.to_string();
    }
    let mut out = String::new();
    out.push_str(payload_body);
    out.push_str("\n\n## Redeploy required\n\nAfter this PR merges, the operator must redeploy the following targets:\n\n");
    for target in redeploy_required {
        out.push_str("- `");
        out.push_str(redeploy_target_kebab(*target));
        out.push_str("`\n");
    }
    out.push_str("\nRun `captain redeploy --target <target>` (or `--target all`) to rebuild.");
    out
}

/// Kebab-case wire name for a `RedeployTarget`. Independent of serde
/// (which uses snake_case for this enum) — the PR body is
/// operator-facing prose, not a serialized payload.
fn redeploy_target_kebab(target: RedeployTarget) -> &'static str {
    match target {
        RedeployTarget::Daemon => "daemon",
        RedeployTarget::OrchestratorCli => "orchestrator-cli",
        RedeployTarget::CaptainCli => "captain-cli",
    }
}

/// Parsed PR-creation response: the bits the shipper forwards to
/// `ci-watcher-agentry` via `emit_message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrCreateResponse {
    pub pr_number: i64,
    pub pr_url: String,
}

/// The classified result of the shipper's ship-after-push PR step, replacing
/// the create-only success/failure binary.
///
/// Ship-after-push is idempotent: the branch push has already updated whatever
/// PR exists for `(head, base)`, so the PR step's job is to GUARANTEE an
/// open-or-merged PR exists and hand its identity to the ci-watcher — not to
/// insist on having created it.
///
/// Distinct from [`PrCreateResponse`], which is the parsed shape of one
/// successful forge create/lookup response; `PrCreateOutcome` classifies
/// WHICH ship-after-push situation produced that identity (or the one failure
/// that produces none). Distinct from `RebaseOutcome`, which classifies the
/// pr-rebaser's rebase attempt on an already-adopted PR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrCreateOutcome {
    /// The forge accepted the create call; the new PR's identity is known.
    Created(PrCreateResponse),
    /// An OPEN PR for the same `(head, base)` already existed (forge 409 on
    /// create). The push already updated its head; the shipper adopts it and
    /// re-emits the shipper-shaped handoff.
    AdoptedExisting(PrCreateResponse),
    /// A MERGED PR for the same head exists; the work is on the base branch.
    /// Verdicts Shipped with the merged PR identity — nothing to watch.
    AlreadyMerged(PrCreateResponse),
    /// A CLOSED-unmerged PR exists and the forge refuses a new one. The only
    /// variant that routes to Failed.
    RejectedClosed { motive: String },
}

/// Classify the ship-after-push PR step outcome.
///
/// Pure over the forge response/lookup data — no I/O. The binary does the
/// I/O (POST, optional GET lookup after 409) and passes the data in; peer
/// tests pin all four [`PrCreateOutcome`] variants without a live forge.
///
/// `post_http_status` is the HTTP status code of the `POST /repos/.../pulls`
/// call. `post_body` is the parsed JSON response body (used for the 2xx case
/// to extract `html_url`/`number`; ignored for 409 classification).
/// `existing_pr` is the first PR found for `(head, base)` via GET lookup
/// after a 409; its `state` ("open"/"closed") and `merged` (bool) fields
/// (with `merged_at` as a fallback) discriminate the `AdoptedExisting` /
/// `AlreadyMerged` / `RejectedClosed` sub-variants. `None` when the POST
/// returned 2xx (no lookup needed) or when the GET lookup found nothing.
pub fn classify_pr_create(
    post_http_status: u16,
    post_body: &Value,
    existing_pr: Option<&Value>,
) -> PrCreateOutcome {
    if post_http_status == 200 || post_http_status == 201 {
        return match parse_pr_response(post_body) {
            Some(pr) => PrCreateOutcome::Created(pr),
            None => PrCreateOutcome::RejectedClosed {
                motive: format!(
                    "pr_create_response_parse_failed (status {post_http_status})"
                ),
            },
        };
    }

    if post_http_status == 409 {
        let Some(pr_json) = existing_pr else {
            return PrCreateOutcome::RejectedClosed {
                motive: "duplicate_pr_409_no_existing_pr_found".into(),
            };
        };
        let state = pr_json
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("");
        let merged = pr_json.get("merged").and_then(Value::as_bool).unwrap_or(false)
            || pr_json
                .get("merged_at")
                .and_then(Value::as_str)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
        return match parse_pr_response(pr_json) {
            Some(pr) if state == "open" => PrCreateOutcome::AdoptedExisting(pr),
            Some(pr) if merged => PrCreateOutcome::AlreadyMerged(pr),
            Some(pr) => PrCreateOutcome::RejectedClosed {
                motive: format!(
                    "closed_unmerged_pr_blocks_create (pr #{})",
                    pr.pr_number
                ),
            },
            None => PrCreateOutcome::RejectedClosed {
                motive: "existing_pr_parse_failed".into(),
            },
        };
    }

    PrCreateOutcome::RejectedClosed {
        motive: format!("pr_create_http_{post_http_status}"),
    }
}

/// Parse the forge's pull-create JSON response. Mirrors bash
/// `jq -r '.html_url // ""'` + `jq -r '.number // 0'`.
///
/// Returns `None` when `html_url` is missing/empty/null (the bash
/// `[ -z "$pr_url" ] || [ "$pr_url" = "null" ]` failure check).
pub fn parse_pr_response(resp: &Value) -> Option<PrCreateResponse> {
    let pr_url = resp.get("html_url").and_then(Value::as_str)?;
    if pr_url.is_empty() {
        return None;
    }
    let pr_number = resp.get("number").and_then(Value::as_i64).unwrap_or(0);
    Some(PrCreateResponse {
        pr_number,
        pr_url: pr_url.to_string(),
    })
}

/// Parsed brief payload as consumed by the shipper runner. Defaults
/// mirror the bash `jq -r '... // "..."'` fall-through values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipperPayload {
    pub brief_id: String,
    pub target_repo: String,
    pub base_branch: String,
    pub pr_title: String,
    pub pr_body: String,
    pub forge_host: String,
    pub redeploy_required: Vec<RedeployTarget>,
}

/// Reasons [`parse_shipper_payload`] rejects a bundle. The runner translates
/// each into a structured `done failed` with a stable `cause` slug.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShipperPayloadError {
    /// `brief.payload.forge_host` is absent or empty. Post-#588 the daemon's
    /// spawner cascade guarantees this field is populated; missing here means
    /// the daemon failed to inject it, not that we should fall back.
    MissingForgeHost,
}

impl ShipperPayloadError {
    /// Stable `cause` slug for the emitted `done failed` reason.
    #[must_use]
    pub fn cause(&self) -> &'static str {
        match self {
            Self::MissingForgeHost => "forge_host_missing_in_bundle",
        }
    }
}

/// Extract the shipper inputs from a startup bundle JSON value.
///
/// forge_host is daemon-populated at spawn (substrate guarantee post-#588);
/// runner errors hard if absent.
pub fn parse_shipper_payload(bundle: &Value) -> Result<ShipperPayload, ShipperPayloadError> {
    let brief_id = pointer_str(bundle, "/brief/id").to_string();
    let target_repo = pointer_str_or(bundle, "/brief/payload/target_repo", "yg/agentry");
    let base_branch = pointer_str_or(bundle, "/brief/payload/base_branch", "develop");
    let default_title = format!("auto({brief_id})");
    let pr_title = pointer_str_or(bundle, "/brief/payload/pr_title", &default_title);
    let pr_body = pointer_str_or(
        bundle,
        "/brief/payload/pr_body",
        "Agentry-produced PR. See brief trace stream.",
    );
    let forge_host = bundle
        .pointer("/brief/payload/forge_host")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(ShipperPayloadError::MissingForgeHost)?
        .to_string();
    let redeploy_required = bundle
        .pointer("/brief/redeploy_required")
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value::<Vec<RedeployTarget>>(v.clone()).ok())
        .unwrap_or_default();
    Ok(ShipperPayload {
        brief_id,
        target_repo,
        base_branch,
        pr_title,
        pr_body,
        forge_host,
        redeploy_required,
    })
}

/// Split `target_repo` (`"owner/repo"`) into `(owner, repo)`. Empty
/// strings on either side when the slash is missing.
pub fn split_target_repo(target_repo: &str) -> (String, String) {
    let mut parts = target_repo.splitn(2, '/');
    let owner = parts.next().unwrap_or("").to_string();
    let repo_name = parts.next().unwrap_or("").to_string();
    (owner, repo_name)
}
