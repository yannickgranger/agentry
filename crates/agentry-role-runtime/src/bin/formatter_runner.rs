//! formatter-runner — deterministic post-coder auto-format for `formatter-agentry`.
//!
//! Issue #1581. The destination of #1576 (the coder is toolchain-free; fmt
//! belongs to the toolchain tier). Sits as the single sequential node between
//! the coder and the verifier fan-out: after the coder's `commit_and_push_v1`
//! lands on `origin/auto/<brief_id>`, this runner reformats and re-publishes so
//! `cargo fmt --check` in CI passes by construction and fmt is never a coder
//! rework reason.
//!
//! ## Phases
//! 1. Read the startup bundle on stdin; extract `brief_id` (`/brief/id`).
//! 2. `cargo fmt --all` in `/workspace` (auto-fix).
//! 3. `commit_and_push_v1(brief_id, <msg>, /workspace)` — commits the fmt delta
//!    on top of the coder's commit and pushes to `origin/auto/<brief_id>`;
//!    `NothingToCommit` when the tree was already formatted.
//! 4. Emit `done shipped` (always) with a `{format: reformatted|already_clean}`
//!    event.
//!
//! ## Degrade-open (per `ac_verifier.md` philosophy)
//! Every error path emits an event + `done shipped`, never `done failed`: a
//! formatter hiccup must never strand a brief. A `cargo fmt` failure means the
//! code does not parse — that is the coder's to fix and `reviewer-mechanical`'s
//! `cargo build` surfaces it; a push failure leaves CI's `cargo fmt --check` as
//! the backstop. `DoneGuard` covers any unwound path (EPIC #161 B0 invariant).

use std::path::Path;
use std::process::Command;

use agentry_role_runtime::bundle::{pointer_str, read_bundle_value};
use agentry_role_runtime::formatter::FormatOutcome;
use agentry_role_runtime::git_diff::commit_and_push_v1;
use agentry_role_runtime::trace::{emit_done, emit_event, DoneGuard};
use orchestrator_types::EventVerdict;
use serde_json::json;

const WORKSPACE_DIR: &str = "/workspace";
const FMT_COMMIT_MESSAGE: &str = "style: cargo fmt (formatter-agentry)";

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = match read_bundle_value() {
        Ok(v) => v,
        Err(e) => {
            emit_event(json!({
                "error": "failed to parse startup bundle",
                "detail": e.to_string(),
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
    };

    let brief_id = pointer_str(&bundle, "/brief/id").to_string();
    if brief_id.is_empty() {
        emit_event(json!({
            "error": "no /brief/id in bundle — cannot publish fmt result",
        }));
        emit_done(EventVerdict::Shipped, None);
        return;
    }

    let workspace = Path::new(WORKSPACE_DIR);
    emit_event(json!({"msg": "formatter starting", "brief": brief_id}));

    // Phase 2: cargo fmt (auto-fix). Degrade open on failure — a parse error is
    // the coder's to fix and reviewer-mechanical's cargo build surfaces it.
    match Command::new("cargo")
        .args(["fmt", "--all"])
        .current_dir(workspace)
        .output()
    {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            emit_event(json!({
                "msg": "cargo fmt failed — degrading to shipped (cargo build is the backstop)",
                "detail": String::from_utf8_lossy(&out.stderr)
                    .chars()
                    .take(800)
                    .collect::<String>(),
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
        Err(e) => {
            emit_event(json!({
                "msg": "cargo fmt not runnable — degrading to shipped",
                "detail": e.to_string(),
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
    }

    // Phase 3: publish the fmt delta to origin/auto/<brief_id>.
    match commit_and_push_v1(&brief_id, FMT_COMMIT_MESSAGE, workspace) {
        Ok(outcome) => {
            emit_event(json!({
                "msg": "formatter done",
                "format": FormatOutcome::from_commit(&outcome).label(),
            }));
            emit_done(EventVerdict::Shipped, None);
        }
        Err(e) => {
            emit_event(json!({
                "msg": "fmt commit/push failed — degrading to shipped (CI fmt --check is the backstop)",
                "detail": e,
            }));
            emit_done(EventVerdict::Shipped, None);
        }
    }
}
