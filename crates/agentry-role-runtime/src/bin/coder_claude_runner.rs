//! coder-claude-runner — full role lifecycle for coder-claude-agentry.
//!
//! EPIC #161 Wave 1.2a ported the entrypoint half (bundle parsing, rework
//! banner, prompt build, claude streaming). Wave 1.2b ports the exitpoint
//! half (acceptance eval, self-review claude soft-fail, dead-pub-check,
//! git commit) and merges both into this single binary.
//!
//! With both halves owned by one Rust process the cross-language
//! `/tmp/brief_vars.sh` IPC handle disappears, role state lives in typed
//! Rust structs, and `DoneGuard` works the standard way (any unwound path
//! emits `done failed` so the daemon always sees a terminal event).
//!
//! ## Phases
//!
//! 1. **Entrypoint phase** — read bundle, parse fields, walk
//!    `team_context.messages[].payload.findings[]` for prior blockers,
//!    build the rework banner if applicable, set git config, write the
//!    verb-structured prompt, stream `claude -p` to a transcript.
//! 2. **v1+ topology publish** — if `topology_name` ends in `-vN` for
//!    `N >= 1`, stage + commit + push the coder's edits to
//!    `origin/auto/<brief_id>` via
//!    `git_diff::commit_and_push_v1` (git-remote-as-bus handoff, #1392).
//!    Downstream role containers are born at `origin/<base>` with none of
//!    these edits, so the coder MUST publish here or the diff is empty and
//!    reviewer-claude aborts `cause:empty_diff_after_retry`.
//! 3. **Exitpoint phase** (v0 only) — `git add -A` + has-staged check,
//!    optional self-review claude call (soft-fail — degrades to
//!    `all_applied: true` on transient claude error), optional
//!    `dead-pub-check`, then `git commit`. The coder runs NO Rust
//!    toolchain — fmt, clippy, compilation, and the brief's cargo-bearing
//!    acceptance are the verifier tier's gate (reviewer-mechanical,
//!    rust:1.96), never the coder's (#1494, #1505).
//!
//! Behaviour mirrors `BASH_PRELUDE + CODER_CLAUDE_AGENTRY_SCRIPT +
//! CODER_CLAUDE_AGENTRY_EXITPOINT` bit-for-bit, including the soft-fail
//! semantics of self-review (so a flaky claude call cannot kill an
//! otherwise-correct coder run) and the optional-binary tolerance for
//! `dead-pub-check`.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use agentry_role_runtime::bundle::{
    parse_brief_context, read_and_rotate_prior_rework_decision, read_bundle_value, BriefContext,
    PriorFinding,
};
use agentry_role_runtime::claude::{stream_claude, StreamErr};
use agentry_role_runtime::coder_self_retry::{CoderIo, CoderSelfRetry};
use agentry_role_runtime::git_diff::{
    commit_and_push_v1, commit_disagreement_work, push_disagreement_branch, CommitAndPushOutcome,
    CommitDisagreementOutcome,
};
use agentry_role_runtime::parse_util::tail_bytes;
use agentry_role_runtime::precommit_gate::{
    body_has_verb_syntax, coder_blocking_fence_findings, is_v1_plus_topology,
    rework_conflict_park_decision, rework_divergence_identity_park_decision,
    rework_noop_park_decision, run_fence,
};
use agentry_role_runtime::prompt::{build_coder_prompt, build_recon_prompt};
use agentry_role_runtime::recon_warmstart::read_recon_decision;
use agentry_role_runtime::sandbox::{assert_workspace_cwd, init_permit};
use agentry_role_runtime::trace::{
    emit_done, emit_event, emit_finding, mech_finding_warn, DoneGuard,
};
use coder_precommit::precommit_gate::{decide_gate, parse_new_pub_items, GateDecision, NewPubItem};
use orchestrator_types::{
    DoneReason, EventVerdict, ReworkDecision, REWORK_DECISION_FILENAME,
    REWORK_DECISION_PRIOR_FILENAME,
};
use serde_json::{json, Value};

const WORKSPACE_DIR: &str = "/workspace";
const DEAD_PUB_ERR_TAIL: usize = 4096;

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();
    if let Err(err) = run() {
        emit_event(json!({
            "error": err.event_msg,
            "detail": err.detail,
        }));
        emit_done(
            EventVerdict::Failed,
            Some(DoneReason {
                cause: err.cause.into(),
                exit_code: err.exit_code,
                disagreements: Vec::new(),
            }),
        );
    }
    // On Ok the run() body has already called emit_done(Shipped|Failed)
    // explicitly via the shipping path. DoneGuard catches anything else.
}

#[derive(Debug)]
struct RunErr {
    event_msg: &'static str,
    detail: String,
    cause: &'static str,
    exit_code: Option<i32>,
}

fn run() -> Result<(), RunErr> {
    let ctx = parse_startup_context()?;

    // ----- Recon pass (read-only first pass of the two-pass recon
    // lifecycle) -----
    //
    // The spawner injects `AGENTRY_RECON_PASS=1` ONLY on the FSM-suppressed
    // recon pass (`LocalPodmanExecutor::dispatch` → `plan_passes` pass 1, via
    // `spawner::recon_pass_env_arg`). When present we run the recon flow and
    // RETURN before the normal entrypoint prompt / stream / commit flow: the
    // recon pass's job is solely to leave `/recon/decision.json` for the
    // write-pass gate; its outcome is discarded by dispatch (slice 1500). The
    // write-pass setup (GITEA_TOKEN, ~/.claude, git config) is delegated to
    // `setup_write_pass_config` so the recon pass exits above without reaching
    // it. When the env var is ABSENT the whole branch is skipped and the write
    // pass runs byte-identical to the pre-recon path.
    if std::env::var("AGENTRY_RECON_PASS").is_ok() {
        return run_recon_pass(&ctx);
    }

    setup_write_pass_config()?;

    // ----- Rework conflict early exit -----
    //
    // Before any write-pass work: if the recon pass diagnosed a conflict (a
    // ReworkEntry::Conflict entry in the ReworkDecision), route through the
    // CoderDisagreed park immediately — the write pass never attempts the
    // conflicted work. Budget-neutral: no stream, no commit, no push.
    if let Some(result) = try_emit_rework_conflict_park(&ctx) {
        return result;
    }

    // ----- Divergence-identity backstop (#1737 R2b) -----
    //
    // Before any write-pass work: if the current round's ReworkDecision
    // declares the same divergence approach as the prior round's for the same
    // finding (artifact diff on the wire, mechanical identity check), route
    // through the CoderDisagreed park — the same finding surviving a full
    // rework round with an unchanged declared approach reaches the captain's
    // decision queue rather than spawning round N+1. Budget-neutral. Inert
    // when no prior-round archive exists (first rework round has nothing to
    // compare — PRESERVE R1/R2a byte-for-byte).
    if let Some(result) = try_emit_rework_divergence_identity_park(&ctx) {
        return result;
    }

    // ----- Entrypoint phase: rework banner, prompt, claude stream -----

    if !ctx.blocker_findings.is_empty() {
        emit_event(json!({
            "msg": "rework iteration — injecting prior findings into prompt",
            "blocker_count": ctx.blocker_findings.len(),
        }));
    }

    emit_event(json!({
        "msg": "workspace worktree ready",
        "branch": ctx.branch,
    }));

    if !ctx.allowed_tools.is_empty() {
        emit_event(json!({
            "msg": "allowed_tools propagated from permit",
            "patterns": ctx.allowed_tools,
        }));
    }

    // Warm-start (#2065): carry the recon pass's own gate-verified ReconDecision
    // into the write boot so it starts from the signatures it already resolved
    // rather than re-discovering cold. Absent / unparseable => None => the prompt
    // is byte-identical to the pre-#2065 path (degrade-safe; a role with no recon
    // pass has no decision.json).
    let recon = read_recon_decision(Path::new(RECON_SCRATCH_DIR));
    let prompt = build_coder_prompt(
        &ctx.base_branch,
        &ctx.branch,
        &ctx.rework_banner,
        &ctx.issue_title,
        &ctx.issue_body,
        recon.as_ref(),
    );
    emit_event(json!({
        "msg": "calling claude -p",
        "prompt_bytes": prompt.len(),
    }));

    let reply = call_coder_claude(&ctx, &prompt)?;
    emit_event(json!({
        "msg": "claude reply received",
        "bytes": reply.len(),
    }));

    // ----- v1+ topology publish -----

    if is_v1_plus_topology(&ctx.topology_name) {
        // git-remote-as-bus handoff (#1392): the coder MUST publish its edits
        // to origin/auto/<brief_id> — under the ephemeral container lifecycle
        // each downstream role is born at origin/<base> with none of these
        // edits, so skipping the push (the old "git-operator role does it"
        // model, which assumed a shared worktree the ephemeral lifecycle
        // removed and was never wired into agentry-self-host-v0) leaves an
        // empty diff and reviewer-claude aborts cause:empty_diff_after_retry.
        handle_v1plus_publish(&ctx)
    } else {
        // ----- Exitpoint phase (v0 topologies) -----
        exitpoint_phase(&ctx)
    }
}

/// Map [`stream_claude`] errors to [`RunErr`] for the write-pass coder stream.
fn call_coder_claude(ctx: &BriefContext, prompt: &str) -> Result<String, RunErr> {
    match stream_claude(&ctx.brief_id, ".coder", prompt, &ctx.allowed_tools) {
        Ok(r) => Ok(r),
        Err(StreamErr::ClaudeFailed { exit_code, detail }) => Err(RunErr {
            event_msg: "claude -p failed",
            detail,
            cause: "claude_failed",
            exit_code: Some(exit_code),
        }),
        Err(StreamErr::TranscriptEmpty { path }) => Err(RunErr {
            event_msg: "tee_or_transcript_write_failed",
            detail: path,
            cause: "transcript_empty",
            exit_code: None,
        }),
        Err(StreamErr::ScopeKilled { tool, path }) => Err(RunErr {
            event_msg: "session killed by fs:write permit fence",
            detail: format!("{tool} -> {path}"),
            cause: "scope_violation_kill",
            exit_code: None,
        }),
    }
}

// ---------------------------------------------------------------------------
// Recon pass
// ---------------------------------------------------------------------------

/// Scratch dir bound at container path `/recon` on both coder passes.
const RECON_SCRATCH_DIR: &str = "/recon";

/// Run the read-only recon pass of the two-pass recon lifecycle
/// (`specs/concepts/recon_gate.md`). Build the recon prompt, stream claude to a
/// distinct `.recon` transcript, emit `done(Shipped)`, and return.
///
/// The recon pass's job is solely to leave `/recon/decision.json` for the
/// write-pass gate; dispatch discards this pass's outcome (slice 1500). A
/// missing or empty decision is NOT failed here — the write-pass gate
/// (`recon_decision_gate`) is the single enforcement point and blocks the write
/// pass with the proper Blocker. Even a claude stream failure ships: the
/// outcome is discarded and the absent decision triggers the gate's block, so
/// failing here would only duplicate the gate's verdict on a discarded pass.
///
/// On REWORK attempts (`ctx.blocker_findings` non-empty) this additionally:
/// 1. Reads the prior round's `ReworkDecision` artifact (if present) as
///    prompt context.
/// 2. Deletes the prior artifact so the write-pass gate cannot see a stale
///    version — the staleness mechanism (`bundle::read_and_rotate_prior_rework_decision`).
/// 3. Instructs claude to emit a fresh `ReworkDecision` alongside `ReconDecision`.
fn run_recon_pass(ctx: &BriefContext) -> Result<(), RunErr> {
    emit_event(json!({
        "msg": "recon pass — read-only; emitting ReconDecision to /recon/decision.json",
        "branch": ctx.branch,
        "is_rework": !ctx.blocker_findings.is_empty(),
    }));

    // Composed from the two shared constants so a rename of either propagates here.
    let rework_decision_path = format!("{}/{}", RECON_SCRATCH_DIR, REWORK_DECISION_FILENAME);

    // On rework: read + delete the prior ReworkDecision artifact before calling
    // claude so the write-pass gate cannot be unlocked by a stale prior-round file.
    let prior_rework_decision =
        if ctx.blocker_findings.is_empty() {
            None
        } else {
            let prior = read_and_rotate_prior_rework_decision(Path::new(RECON_SCRATCH_DIR))
                .map_err(|e| RunErr {
                    event_msg: "rework decision rotation failed — staleness invariant violated",
                    detail: e.to_string(),
                    cause: "rework_decision_rotation_failed",
                    exit_code: None,
                })?;
            emit_event(json!({
                "msg": "rework recon: prior ReworkDecision rotated",
                "had_prior": prior.is_some(),
            }));
            prior
        };

    let prompt = build_recon_prompt(
        &ctx.base_branch,
        &ctx.branch,
        &ctx.issue_title,
        &ctx.issue_body,
        &ctx.blocker_findings,
        prior_rework_decision.as_deref(),
        &rework_decision_path,
    );
    emit_event(json!({
        "msg": "calling claude -p (recon)",
        "prompt_bytes": prompt.len(),
    }));

    match stream_claude(&ctx.brief_id, ".recon", &prompt, &ctx.allowed_tools) {
        Ok(reply) => {
            emit_event(json!({
                "msg": "recon claude reply received",
                "bytes": reply.len(),
            }));
        }
        Err(StreamErr::ClaudeFailed { exit_code, detail }) => {
            emit_event(json!({
                "warn": "recon claude -p failed; recon pass discarded, write-pass gate will block on missing decision",
                "exit_code": exit_code,
                "detail": detail,
            }));
        }
        Err(StreamErr::TranscriptEmpty { path }) => {
            emit_event(json!({
                "warn": "recon transcript empty; recon pass discarded, write-pass gate will block on missing decision",
                "transcript_path": path,
            }));
        }
        Err(StreamErr::ScopeKilled { tool, path }) => {
            emit_event(json!({
                "warn": "recon session killed by fs:write permit fence; recon pass discarded, write-pass gate will block on missing decision",
                "tool": tool,
                "path": path,
            }));
        }
    }

    // The recon pass outcome is discarded by dispatch; the write-pass gate is
    // the single enforcement point for the decision artifact. Ship.
    emit_done(EventVerdict::Shipped, None);
    Ok(())
}

// ---------------------------------------------------------------------------
// Rework conflict early exit
// ---------------------------------------------------------------------------

/// On a rework attempt that carries one or more `Conflict` entries in the
/// `ReworkDecision`, emit the disagreement park (cause
/// `CAUSE_REWORK_CONFLICT_DISAGREED`) and return `Some(Ok(()))` so `run()`
/// exits before any write-pass work. Returns `None` when:
/// - it is a first attempt (no blocker findings), OR
/// - the `ReworkDecision` file is absent or unparseable (gate would have
///   blocked, so this degrades open — the write pass proceeds), OR
/// - every entry is `RootCause` (no conflict detected — write pass proceeds).
fn try_emit_rework_conflict_park(ctx: &BriefContext) -> Option<Result<(), RunErr>> {
    if ctx.blocker_findings.is_empty() {
        return None;
    }
    let path = format!("{}/{}", RECON_SCRATCH_DIR, REWORK_DECISION_FILENAME);
    let raw = std::fs::read_to_string(&path).ok()?;
    let decision: ReworkDecision = serde_json::from_str(&raw).ok()?;
    let disagreements = rework_conflict_park_decision(&decision, &ctx.blocker_findings)?;
    emit_event(json!({
        "msg": "rework recon diagnosed conflicts — parking for captain decision, no write attempt",
        "conflict_count": disagreements.len(),
    }));
    emit_done(
        EventVerdict::Failed,
        Some(DoneReason {
            cause: orchestrator_types::CAUSE_REWORK_CONFLICT_DISAGREED.into(),
            exit_code: None,
            disagreements,
        }),
    );
    Some(Ok(()))
}

// ---------------------------------------------------------------------------
// Divergence-identity backstop
// ---------------------------------------------------------------------------

/// Check whether the current round's `ReworkDecision` declares the same
/// divergence approach as the prior round's for any `finding_ordinal`. If so,
/// emit the captain-decision park (`CAUSE_REWORK_CONFLICT_DISAGREED`) carrying
/// both rounds' entries in the payload and return `Some(Ok(()))` so `run()`
/// exits before any write-pass work.
///
/// Returns `None` when:
/// - it is a first attempt (no blocker findings), OR
/// - the current `ReworkDecision` is absent or unparseable (gate handles), OR
/// - the prior-round archive is absent (first rework round — backstop inert), OR
/// - all divergence strings differ (genuinely different approaches — proceed).
fn try_emit_rework_divergence_identity_park(ctx: &BriefContext) -> Option<Result<(), RunErr>> {
    if ctx.blocker_findings.is_empty() {
        return None;
    }
    let current_path = format!("{}/{}", RECON_SCRATCH_DIR, REWORK_DECISION_FILENAME);
    let prior_path = format!("{}/{}", RECON_SCRATCH_DIR, REWORK_DECISION_PRIOR_FILENAME);
    let current_raw = std::fs::read_to_string(&current_path).ok()?;
    let current: ReworkDecision = serde_json::from_str(&current_raw).ok()?;
    let prior_raw = std::fs::read_to_string(&prior_path).ok()?;
    let prior: ReworkDecision = serde_json::from_str(&prior_raw).ok()?;
    let disagreements =
        rework_divergence_identity_park_decision(&current, &prior, &ctx.blocker_findings)?;
    emit_event(json!({
        "msg": "rework recon declared identical divergence to prior round — identity backstop: parking for captain decision",
        "identity_count": disagreements.len(),
    }));
    emit_done(
        EventVerdict::Failed,
        Some(DoneReason {
            cause: orchestrator_types::CAUSE_REWORK_CONFLICT_DISAGREED.into(),
            exit_code: None,
            disagreements,
        }),
    );
    Some(Ok(()))
}

// ---------------------------------------------------------------------------
// Exitpoint phase
// ---------------------------------------------------------------------------

fn exitpoint_phase(ctx: &BriefContext) -> Result<(), RunErr> {
    let mut io = IoImpl {
        allowed_tools: ctx.allowed_tools.clone(),
    };

    // True no-op probe: short-circuit only when the working tree has
    // zero changes across ALL extensions. The previous .rs-only probe
    // silently bypassed the brief's acceptance for non-.rs diffs
    // (cypher, spec updates, docs, seed JSON), which then surfaced
    // downstream as empty_diff.
    if try_short_circuit_clean_tree(&ctx.blocker_findings) {
        return Ok(());
    }

    // 1. Acceptance self-check — NOT run in the coder path (#1505). The
    //    coder tier ships no Rust toolchain (#1494) and must not invoke
    //    cargo: a per-brief multi-GB target/ tree is what drove the #1270
    //    host-disk leak. Shelling the brief's cargo-bearing
    //    `payload.acceptance` here also conflated two distinct things —
    //    acceptance-criteria-ok is NOT "cargo passes". AC verification is the
    //    ac-verifier tier's job (semantic, cheap-model); compilation is the
    //    verifier tier's job (reviewer-mechanical, rust:1.96). The coder's
    //    own local gate is the self-review at step 4 (verb completeness, no
    //    cargo). `CoderSelfRetry::run_acceptance` is retained (pub + tested)
    //    so the gate can be re-wired if the toolchain is re-integrated behind
    //    a compiler-counter measurement — no fence, reversible by design.

    // 2b. Stage everything (incl. untracked NEW files) so the no-op
    //     short-circuit and the subsequent has-staged check see the
    //     same set of changes claude actually made. Previously this
    //     ran AFTER the no-op check, but the no-op check compared
    //     HEAD vs origin/<base> — which is identical when claude has
    //     only uncommitted edits, so EVERY brief tripped the no-op
    //     short-circuit even when claude did real work. See #495 beta
    //     v5/v6 failures.
    git_add_all().map_err(|e| RunErr {
        event_msg: "git add -A failed",
        detail: e,
        cause: "git_add_failed",
        exit_code: None,
    })?;

    // 2c. No-op short-circuit: acceptance passed, but the staged diff
    //     against origin/<base> is empty.
    if try_short_circuit_noop_against_base(ctx) {
        return Ok(());
    }

    // 3. has-staged check (defensive — should be identical to no-op
    //    Ok(false) above unless the diff probe itself errored).
    if !git_has_staged_changes().map_err(|e| RunErr {
        event_msg: "git diff --cached check failed",
        detail: e,
        cause: "git_check_failed",
        exit_code: None,
    })? {
        emit_event(json!({"error": "no changes produced"}));
        emit_done(
            EventVerdict::Failed,
            Some(DoneReason {
                cause: "no_changes".into(),
                exit_code: None,
                disagreements: Vec::new(),
            }),
        );
        return Ok(());
    }

    run_commit_pipeline(ctx, &mut io)
}

// ---------------------------------------------------------------------------
// v1+ topology helpers
// ---------------------------------------------------------------------------

/// Stage, commit, and push the coder's edits to `origin/auto/<brief_id>` for
/// v1+ topologies. Called from `run()` to keep the match out of `run()`'s
/// complexity budget (git-remote-as-bus handoff, #1392).
fn handle_v1plus_publish(ctx: &BriefContext) -> Result<(), RunErr> {
    let message = format!("auto({}): {}", ctx.brief_id, ctx.issue_title);
    match commit_and_push_v1(&ctx.brief_id, &message, Path::new(WORKSPACE_DIR)) {
        Ok(CommitAndPushOutcome::Pushed) => {
            emit_event(json!({
                "msg": "v1+ coder published work to origin",
                "branch": orchestrator_types::brief::auto_branch(&ctx.brief_id),
            }));
            emit_done(EventVerdict::Shipped, None);
            Ok(())
        }
        Ok(CommitAndPushOutcome::NothingToCommit) => {
            emit_v1plus_noop_outcome(&ctx.blocker_findings);
            Ok(())
        }
        Err(e) => Err(RunErr {
            event_msg: "v1+ commit/push failed",
            detail: e,
            cause: "git_push_failed",
            exit_code: None,
        }),
    }
}

/// Emit the rework-aware done for a v1+ no-op (nothing to commit). Calls
/// `rework_noop_park_decision` so the branch lives here, not in `run()` —
/// the cognitive-complexity constraint on `fn run` forbids new branches there.
fn emit_v1plus_noop_outcome(findings: &[PriorFinding]) {
    match rework_noop_park_decision(findings) {
        None => {
            emit_event(json!({"msg": "v1+ coder produced no changes to publish"}));
            emit_done(EventVerdict::Shipped, None);
        }
        Some(disagreements) => {
            emit_event(json!({
                "msg": "rework produced no changes against blocker findings — parking coder↔verifier disagreement for captain decision",
                "disagreement_count": disagreements.len(),
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: orchestrator_types::CAUSE_REWORK_NOOP_DISAGREED.into(),
                    exit_code: None,
                    disagreements,
                }),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Exitpoint phase — extracted step helpers
// ---------------------------------------------------------------------------

/// Step 0 (no-op probe): emit `done` and return `true` when the working tree
/// has zero changes across ALL extensions. On a rework iteration (findings
/// non-empty) parks a coder↔verifier disagreement instead of shipping — the
/// unchanged tree cannot satisfy the blocker and re-verifying it loops to
/// budget exhaustion. Returns `false` on real work or a probe error (fail safe).
fn try_short_circuit_clean_tree(findings: &[PriorFinding]) -> bool {
    match working_tree_has_any_changes() {
        Ok(false) => {
            emit_event(
                json!({"msg": "exitpoint: working tree has zero changes, skipping cargo gates (fmt/acceptance)"}),
            );
            match rework_noop_park_decision(findings) {
                None => emit_done(EventVerdict::Shipped, None),
                Some(disagreements) => {
                    emit_event(json!({
                        "msg": "rework produced no changes against blocker findings — parking coder↔verifier disagreement for captain decision",
                        "disagreement_count": disagreements.len(),
                    }));
                    emit_done(
                        EventVerdict::Failed,
                        Some(DoneReason {
                            cause: orchestrator_types::CAUSE_REWORK_NOOP_DISAGREED.into(),
                            exit_code: None,
                            disagreements,
                        }),
                    );
                }
            }
            true
        }
        Ok(true) => false,
        Err(detail) => {
            emit_event(
                json!({"msg": "exitpoint: working-tree probe failed; running full gates", "detail": detail}),
            );
            false
        }
    }
}

/// Step 2c (no-op short-circuit against `origin/<base>`): emit `done` and
/// return `true` when the staged diff against base is empty. On a rework
/// iteration (blocker findings present) parks a coder↔verifier disagreement
/// instead of shipping. `false` on real work, or on a probe error (fall
/// through to the has-staged check so the regular `no_changes` path fires).
fn try_short_circuit_noop_against_base(ctx: &BriefContext) -> bool {
    match git_diff_empty_against_base(&ctx.base_branch) {
        Ok(true) => {
            emit_event(json!({
                "msg": "no-op brief — acceptance passed but staged diff against base is empty",
                "base_branch": ctx.base_branch,
                "reason": "coder analysis: work already on base branch (acceptance passed but produced no changes)",
            }));
            match rework_noop_park_decision(&ctx.blocker_findings) {
                None => emit_done(
                    EventVerdict::Shipped,
                    Some(DoneReason {
                        cause: "no_op_short_circuit".into(),
                        exit_code: None,
                        disagreements: Vec::new(),
                    }),
                ),
                Some(disagreements) => {
                    emit_event(json!({
                        "msg": "rework produced no changes against blocker findings — parking coder↔verifier disagreement for captain decision",
                        "disagreement_count": disagreements.len(),
                    }));
                    emit_done(
                        EventVerdict::Failed,
                        Some(DoneReason {
                            cause: orchestrator_types::CAUSE_REWORK_NOOP_DISAGREED.into(),
                            exit_code: None,
                            disagreements,
                        }),
                    );
                }
            }
            true
        }
        Ok(false) => false,
        Err(detail) => {
            emit_event(json!({
                "warn": "no-op probe failed; falling back to has-staged check",
                "detail": detail,
            }));
            false
        }
    }
}

/// Steps 4–6 of the exitpoint pipeline: self-review, dead-pub-check, pre-commit
/// gates, and git commit. Called from `exitpoint_phase` after staging and the
/// no-op short-circuit checks pass. Doc comments from each step move with the
/// block they describe.
///
/// Step 4 (self-review): runs BEFORE `git commit`, so work is staged-but-
/// uncommitted. Diffs the staged INDEX against the merge-base to capture both
/// first-attempt staged work and rework-round committed work (#639 / #715).
/// Step 5 (dead-pub-check): optional binary gate, advisory only.
/// Step 5b (callers gate): reject new pub items with zero in-repo callers.
/// Step 5c (structural fence): clones / complexity / unwraps / callers-zero.
/// Step 6 (git commit): commits staged changes and emits `done(Shipped)`.
fn run_commit_pipeline(ctx: &BriefContext, io: &mut IoImpl) -> Result<(), RunErr> {
    // 4. Self-review (verb completeness) — soft-fail
    if body_has_verb_syntax(&ctx.issue_body) {
        let staged_diff = git_diff_cached_against_base(&ctx.base_branch).unwrap_or_default();
        if CoderSelfRetry::DEFAULT
            .run_self_review(ctx, &staged_diff, io)
            .is_err()
        {
            // run_self_review already emitted its own done failed.
            return Ok(());
        }
    }

    // 5. dead-pub-check (optional)
    if which_on_path("dead-pub-check") {
        run_dead_pub_check_phase(ctx);
    } else {
        emit_event(json!({
            "msg": "dead_pub_check_unavailable",
            "detail": "binary not on PATH; coder gate skipped",
        }));
    }

    // 5b. pre-commit callers gate — reject new pub items with zero in-repo
    //     callers (no allowlist; wire it in or narrow to pub(crate)).
    if run_pre_commit_callers_gate(ctx).is_err() {
        // Gate already emitted findings + done failed.
        return Ok(());
    }

    // 5c. pre-commit structural fence (belt) — clones / complexity / unwraps /
    //     callers-zero, reusing the exact `run_fence` the reviewer runs (single
    //     source, no split-brain). Catching these coder-side lets the coder fix
    //     them in-session before commit instead of bouncing back from the
    //     reviewer. ra-query-unavailable degrades open (the coder image ships
    //     ra-query); the reviewer is the suspenders for anything that escapes.
    if run_pre_commit_fence(ctx).is_err() {
        // Gate already emitted findings + done failed.
        return Ok(());
    }

    // 6. git commit
    let sha = git_commit(&format!("auto({}): {}", ctx.brief_id, ctx.issue_title)).map_err(|e| {
        RunErr {
            event_msg: "git commit failed",
            detail: e,
            cause: "git_commit_failed",
            exit_code: None,
        }
    })?;
    emit_event(json!({
        "msg": "committed",
        "branch": ctx.branch,
        "sha": sha,
    }));

    emit_done(EventVerdict::Shipped, None);
    Ok(())
}

// ---------------------------------------------------------------------------
// Process helpers
// ---------------------------------------------------------------------------

/// Assert the workspace CWD, read and parse the startup bundle, set the
/// process-global permit, and return the populated `BriefContext`. Grouped
/// here to remove two `?`-form early exits from `run()`.
fn parse_startup_context() -> Result<BriefContext, RunErr> {
    // Defensive: the container's /workspace bind-mount must exist and be
    // the process's current_dir. If a host-side workspace cleanup race has
    // removed or unmounted /workspace mid-run, set_current_dir surfaces
    // ENOENT cleanly and the runner exits via the existing RunErr ->
    // DoneReason path with a distinct cause that post-mortem-clusterer
    // can recognise. Without this guard, downstream spawned commands hit
    // `sh: 0: getcwd() failed` and the coder attempts off-rails recovery
    // (PATH-hijack wrapper scripts in /usr/local/cargo/bin/), per #958.
    assert_workspace_cwd(WORKSPACE_DIR).map_err(|detail| RunErr {
        event_msg: "workspace dir unreachable at coder startup",
        detail,
        cause: "env_failure_cwd_unreachable",
        exit_code: None,
    })?;
    let bundle = read_bundle_value().map_err(|e| RunErr {
        event_msg: "failed to parse startup bundle",
        detail: e.to_string(),
        cause: "bundle_parse_failed",
        exit_code: None,
    })?;
    // Set the process-global permit so the claude stream loop enforces the
    // signed fs:write scope inline on BOTH the .coder and .self-review
    // streams (coder role only — slice 2/3 of #724).
    init_permit(&bundle);
    Ok(parse_brief_context(&bundle))
}

/// Validate `GITEA_TOKEN`, create `~/.claude`, and set global git identity.
/// All three are write-pass concerns (push/commit) that the recon pass must
/// never reach; grouped here so `run()` holds no branch for them.
fn setup_write_pass_config() -> Result<(), RunErr> {
    if std::env::var("GITEA_TOKEN")
        .map(|s| s.is_empty())
        .unwrap_or(true)
    {
        return Err(RunErr {
            event_msg: "GITEA_TOKEN not in env",
            detail: String::new(),
            cause: "gitea_token_missing",
            exit_code: None,
        });
    }
    let _ = fs::create_dir_all("/root/.claude");
    git_config_global(&[
        ("user.email", "coder-claude-agentry@agentry.lab"),
        ("user.name", "coder-claude-agentry"),
        ("http.sslVerify", "false"),
    ])
    .map_err(|e| RunErr {
        event_msg: "git config --global failed",
        detail: e,
        cause: "git_config_failed",
        exit_code: None,
    })
}

fn git_config_global(pairs: &[(&str, &str)]) -> Result<(), String> {
    for (k, v) in pairs {
        let out = Command::new("git")
            .arg("config")
            .arg("--global")
            .arg(k)
            .arg(v)
            .current_dir(WORKSPACE_DIR)
            .output()
            .map_err(|e| format!("spawn git config {k}: {e}"))?;
        if !out.status.success() {
            let detail = String::from_utf8_lossy(&out.stderr);
            return Err(format!("git config {k}={v}: {detail}"));
        }
    }
    let dot_git = Path::new(WORKSPACE_DIR).join(".git");
    if !dot_git.is_dir() && !dot_git.is_file() {
        return Err(format!("{WORKSPACE_DIR} is not a git repo"));
    }
    Ok(())
}

fn which_on_path(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn run_acceptance(acceptance: &str) -> Result<(), Vec<u8>> {
    // Bash uses `eval "$acceptance"`; sh -c is the POSIX equivalent.
    // Brief author is trusted (claude itself dispatches), but isolate the
    // working dir to /workspace and don't propagate the runner's stdin.
    let out = Command::new("sh")
        .arg("-c")
        .arg(acceptance)
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("spawn sh -c acceptance: {e}").into_bytes())?;
    if out.status.success() {
        Ok(())
    } else {
        let mut combined = out.stderr;
        if !out.stdout.is_empty() {
            combined.extend_from_slice(b"\n---stdout---\n");
            combined.extend_from_slice(&out.stdout);
        }
        Err(combined)
    }
}

fn git_add_all() -> Result<(), String> {
    let out = Command::new("git")
        .arg("add")
        .arg("-A")
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git add: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(())
}

/// Probe whether the STAGED diff against `origin/<base_branch>` is
/// empty. `Ok(true)` ⇒ no changes produced (no-op short-circuit
/// candidate); `Ok(false)` ⇒ real changes present; `Err(_)` on I/O
/// failure (caller falls back to the regular has-staged check).
///
/// Uses `--cached origin/<base>` (not `origin/<base>...HEAD`) so the
/// probe catches the coder's uncommitted-but-staged edits AND new
/// untracked files claude added via Write. Caller must run
/// `git_add_all()` before this so claude's working-tree edits are in
/// the index. Comparing `...HEAD` was a latent bug — HEAD == base
/// when claude has only uncommitted edits, so every real-work brief
/// tripped the no-op short-circuit (#495 beta v5/v6 failures).
fn git_diff_empty_against_base(base_branch: &str) -> Result<bool, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("--quiet")
        .arg(format!("origin/{base_branch}"))
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git diff --cached --quiet: {e}"))?;
    match out.status.code() {
        // `--quiet` is exit 0 when there is no diff, exit 1 when there
        // is one. Anything else is a probe failure (bad ref, repo
        // corruption, …) — surface it so the caller can degrade.
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        Some(code) => Err(format!(
            "git diff exit {code}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        None => Err(format!(
            "git diff terminated by signal: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

fn working_tree_has_any_changes() -> Result<bool, String> {
    agentry_role_runtime::git_diff::working_tree_has_any_changes_in(std::path::Path::new(
        WORKSPACE_DIR,
    ))
}

fn git_has_staged_changes() -> Result<bool, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("--quiet")
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git diff --cached --quiet: {e}"))?;
    // `--quiet` returns 0 when no diff, 1 when there is a diff.
    Ok(!out.status.success())
}

fn git_diff_cached_u0() -> Result<String, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("-U0")
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git diff --cached -U0: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git_commit(message: &str) -> Result<String, String> {
    let out = Command::new("git")
        .arg("commit")
        .arg("-m")
        .arg(message)
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git commit: {e}"))?;
    if !out.status.success() {
        let mut combined = out.stderr;
        if !out.stdout.is_empty() {
            combined.extend_from_slice(b"\n---stdout---\n");
            combined.extend_from_slice(&out.stdout);
        }
        return Err(String::from_utf8_lossy(&combined).into_owned());
    }
    let sha = Command::new("git")
        .arg("rev-parse")
        .arg("HEAD")
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git rev-parse HEAD: {e}"))?;
    if !sha.status.success() {
        return Err(String::from_utf8_lossy(&sha.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&sha.stdout).trim().to_string())
}

fn git_diff_working_tree_head() -> Result<String, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("HEAD")
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("spawn git diff HEAD: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// ---------------------------------------------------------------------------
// CoderIo adapter for the real execution environment
// ---------------------------------------------------------------------------

/// Real-environment adapter implementing `CoderIo`. All calls delegate to the
/// process-spawn / git helpers defined in this module. Stays in the bin
/// (not the lib) because it owns the concrete side-effect layer.
///
/// `allowed_tools` is the role's tool-pattern list (from the work permit,
/// cf. `BriefContext.allowed_tools`); forwarded to `stream_claude` so the
/// claude CLI is invoked with `--allowedTools <pattern>...` and the
/// per-role fence (`specs/concepts/allowed_tools.md ## AllowedTools`)
/// actually constrains the subprocess.
struct IoImpl {
    allowed_tools: Vec<String>,
}

impl CoderIo for IoImpl {
    fn run_acceptance(&mut self, cmd: &str) -> Result<(), Vec<u8>> {
        run_acceptance(cmd)
    }

    fn stage_all(&mut self) -> std::io::Result<()> {
        git_add_all().map_err(std::io::Error::other)
    }

    fn diff_staged_against_base(&mut self, base_branch: &str) -> String {
        git_diff_cached_against_base(base_branch).unwrap_or_default()
    }

    fn stream_claude(&mut self, brief_id: &str, tag: &str, prompt: &str) -> Option<String> {
        match stream_claude(brief_id, tag, prompt, &self.allowed_tools) {
            Ok(r) => Some(r),
            Err(StreamErr::ClaudeFailed { exit_code, .. }) => {
                emit_event(json!({
                    "warn": "claude call failed; proceeding",
                    "exit_code": exit_code,
                }));
                None
            }
            Err(StreamErr::TranscriptEmpty { path }) => {
                emit_event(json!({
                    "warn": "transcript empty; proceeding",
                    "transcript_path": path,
                }));
                None
            }
            Err(StreamErr::ScopeKilled { tool, path }) => {
                emit_event(json!({
                    "warn": "session killed by fs:write permit fence; proceeding",
                    "tool": tool,
                    "path": path,
                }));
                None
            }
        }
    }

    fn diff_working_tree_head(&mut self) -> String {
        git_diff_working_tree_head().unwrap_or_default()
    }

    fn commit_disagreement(
        &mut self,
        brief_id: &str,
        issue_title: &str,
    ) -> Result<CommitDisagreementOutcome, String> {
        commit_disagreement_work(brief_id, issue_title, Path::new(WORKSPACE_DIR))
    }

    fn push_disagreement(&mut self, brief_id: &str) -> Result<(), String> {
        push_disagreement_branch(brief_id, Path::new(WORKSPACE_DIR))
    }
}

// ---------------------------------------------------------------------------
// dead-pub-check JSONL pipeline
// ---------------------------------------------------------------------------

fn run_dead_pub_check_phase(ctx: &BriefContext) {
    emit_event(json!({"msg": "running dead-pub-check"}));
    let diff_text = match git_diff_cached_u0() {
        Ok(d) => d,
        Err(e) => {
            emit_event(json!({
                "warn": "dead-pub-check: git diff --cached -U0 failed",
                "detail": e,
            }));
            return;
        }
    };
    let sidecar_url = format!("http://agentry-raq-{}:9000/mcp", ctx.brief_id);
    let stdin_payload = json!({
        "diff": diff_text,
        "workspace_root": WORKSPACE_DIR,
        "sidecar_url": sidecar_url,
    })
    .to_string();
    let mut cmd = Command::new("dead-pub-check");
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            emit_event(json!({
                "warn": "dead-pub-check failed",
                "detail": format!("spawn: {e}"),
            }));
            return;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(stdin_payload.as_bytes());
    }
    let out = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => {
            emit_event(json!({
                "warn": "dead-pub-check failed",
                "detail": format!("wait: {e}"),
            }));
            return;
        }
    };
    if !out.status.success() {
        let detail = tail_bytes(&out.stderr, DEAD_PUB_ERR_TAIL);
        emit_event(json!({
            "warn": "dead-pub-check failed",
            "detail": detail,
        }));
        return;
    }
    emit_dead_pub_check_findings(&out.stdout);
}

/// Parse the dead-pub-check JSONL output and emit a finding event per line.
/// Each line is expected to be a JSON object with `severity`, `category`, and
/// `message` fields. Malformed or blank lines are silently skipped (advisory
/// gate; a failing dead-pub-check is never fatal).
fn emit_dead_pub_check_findings(stdout: &[u8]) {
    let body = String::from_utf8_lossy(stdout);
    for line in body.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let sev = v.get("severity").and_then(Value::as_str).unwrap_or("warn");
        let category = v
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("dead-pub")
            .to_string();
        let message = v
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("<malformed finding>")
            .to_string();
        if sev == "warn" {
            emit_finding(&mech_finding_warn("ra-query", &category, &message));
        } else {
            emit_event(json!({
                "msg": "dead_pub_info",
                "severity": sev,
                "category": category,
                "detail": message,
            }));
        }
    }
}

// ---------------------------------------------------------------------------
// Pre-commit callers gate
// ---------------------------------------------------------------------------

fn run_pre_commit_callers_gate(ctx: &BriefContext) -> Result<(), ()> {
    emit_event(json!({"msg": "running pre-commit callers gate"}));

    let diff_text = match git_diff_cached_against_base(&ctx.base_branch) {
        Ok(d) => d,
        Err(e) => {
            emit_event(json!({
                "msg": "pre-commit callers gate skipped",
                "reason": format!("git diff vs base failed: {e}"),
            }));
            return Ok(());
        }
    };
    let items = parse_new_pub_items(&diff_text);
    if items.is_empty() {
        emit_event(json!({"msg": "pre-commit callers gate: no new pub items"}));
        return Ok(());
    }

    let workspace = Path::new(WORKSPACE_DIR);
    let workspace_s = workspace.to_string_lossy().into_owned();
    // Resolve caller counts via the per-brief ra-query sidecar (the coder
    // container has no local ra-query binary — its RaQueryClient::is_available()
    // is always false). The sidecar URL is derived from brief_id; unreachability
    // degrades open via SkippedResolverFailed below (#2042).
    let sidecar_url = format!("http://agentry-raq-{}:9000/mcp", ctx.brief_id);
    let counts = batch_callers_counts_for_items(workspace, &workspace_s, &items, &sidecar_url);
    let decision = decide_gate(true, &items, |item: &NewPubItem| match &counts {
        Ok(map) => map
            .get(&item_key(item))
            .copied()
            .ok_or_else(|| format!("{}:{} missing from batch result", item.file, item.line)),
        Err(e) => Err(e.clone()),
    });
    match decision {
        GateDecision::SkippedNoRaQuery => {
            emit_event(json!({
                "msg": "pre-commit callers gate skipped",
                "reason": "ra-query binary not on PATH",
            }));
            Ok(())
        }
        GateDecision::SkippedResolverFailed(detail) => {
            emit_event(json!({
                "msg": "pre-commit callers gate skipped",
                "reason": format!("ra-query callers failed: {detail}"),
            }));
            Ok(())
        }
        GateDecision::Clean => {
            emit_event(json!({"msg": "pre-commit callers gate: clean"}));
            Ok(())
        }
        GateDecision::BlockersFired(findings) => {
            let count = findings.len();
            for f in &findings {
                emit_finding(f);
            }
            emit_event(json!({
                "error": "pre-commit callers gate: blockers fired",
                "blocker_count": count,
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "pre_commit_callers_gate_failed".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            Err(())
        }
    }
}

// Pre-commit structural fence (belt)
// ---------------------------------------------------------------------------

/// Coder-side belt: run the same `run_fence` the reviewer runs (clones /
/// complexity / unwraps / callers-zero) over the changed files and fail the
/// pre-commit gate on any real Blocker, so the coder fixes it in-session
/// rather than bouncing back from the reviewer (suspenders). `ra-query`
/// unavailability degrades open via [`coder_blocking_fence_findings`].
fn run_pre_commit_fence(ctx: &BriefContext) -> Result<(), ()> {
    emit_event(json!({"msg": "running pre-commit structural fence"}));
    let findings = run_fence(Path::new(WORKSPACE_DIR), &ctx.base_branch);
    let blockers = coder_blocking_fence_findings(&findings);
    if blockers.is_empty() {
        emit_event(json!({"msg": "pre-commit structural fence: clean"}));
        return Ok(());
    }
    let count = blockers.len();
    for &f in &blockers {
        emit_finding(f);
    }
    emit_event(json!({
        "error": "pre-commit structural fence: blockers fired",
        "blocker_count": count,
    }));
    emit_done(
        EventVerdict::Failed,
        Some(DoneReason {
            cause: "pre_commit_fence_failed".into(),
            exit_code: None,
            disagreements: Vec::new(),
        }),
    );
    Err(())
}

/// Diff the staged INDEX against the merge-base with `origin/<base_branch>`.
///
/// Used by pre-commit gates (self-review and the callers gate) that run BEFORE
/// the coder's `git commit`. At that point the work is staged but not
/// committed, so the committed form (the `origin/<base>...HEAD` range) returns
/// empty and the gate false-flags every change as unapplied — the #715
/// regression. `--merge-base origin/<base> --cached` diffs the index
/// against the branch-point, so it captures BOTH a first attempt's
/// staged-uncommitted work AND a rework round's already-committed-since-base
/// work (#639's case). It is also robust to `origin/<base>` advancing while
/// the brief runs: the merge-base anchors the diff to the branch-point, so an
/// advanced base does not inject spurious deletions the way a two-dot
/// `--cached origin/<base>` would.
fn git_diff_cached_against_base(base_branch: &str) -> Result<String, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("--merge-base")
        .arg(format!("origin/{base_branch}"))
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("spawn git diff --cached --merge-base: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Stable lookup key for a parsed new-pub item within one gate run.
fn item_key(item: &NewPubItem) -> (String, u32, String) {
    (item.file.clone(), item.line, item.bare_name.clone())
}

/// Resolve every item's caller count via the per-brief ra-query sidecar MCP
/// (`specs/concepts/ra_query.md ## RaQueryClient`). Items whose column cannot
/// be determined are excluded and degrade open as count 1. `Err` when the
/// sidecar is unreachable on the first call — `decide_gate` routes that to
/// `SkippedResolverFailed` so the gate degrades open (#2042). Mid-run per-
/// position sidecar errors absorb inside `callers_batch_counts_via_sidecar`
/// as `Some(1)` ("has callers"); those never reach the outer `Err` path.
fn batch_callers_counts_for_items(
    workspace: &Path,
    workspace_s: &str,
    items: &[NewPubItem],
    sidecar_url: &str,
) -> Result<HashMap<(String, u32, String), usize>, String> {
    use coder_precommit::ra_query::{RaQueryClient, RaQueryOutcome};

    let mut map = HashMap::new();
    let mut resolvable: Vec<&NewPubItem> = Vec::new();
    let mut positions: Vec<String> = Vec::new();
    for item in items {
        let abs = workspace.join(&item.file);
        let col = {
            let content = fs::read_to_string(&abs).unwrap_or_default();
            let target = content
                .lines()
                .nth(item.line.saturating_sub(1) as usize)
                .unwrap_or("");
            target.find(&item.bare_name).map(|off| off + 1).unwrap_or(0)
        };
        if col == 0 {
            map.insert(item_key(item), 1); // position unresolvable — degrade open
            continue;
        }
        positions.push(format!("{}:{}:{}", abs.to_string_lossy(), item.line, col));
        resolvable.push(item);
    }
    let counts =
        match RaQueryClient::callers_batch_counts_via_sidecar(&positions, workspace_s, sidecar_url)
        {
            RaQueryOutcome::Ok(counts) => counts,
            RaQueryOutcome::BinaryMissing => {
                return Err("ra-query sidecar: unreachable".into());
            }
            RaQueryOutcome::ProcessFailed { stderr } => {
                return Err(format!("ra-query sidecar: {}", stderr.trim()));
            }
            RaQueryOutcome::MalformedJson { detail } => {
                return Err(format!("ra-query sidecar json: {detail}"));
            }
        };
    for (item, count) in resolvable.iter().zip(counts) {
        // An entry without a recognisable callers shape keeps the historical
        // missing-field-reads-as-zero semantic of the per-item resolver.
        map.insert(item_key(item), count.unwrap_or(0));
    }
    Ok(map)
}
