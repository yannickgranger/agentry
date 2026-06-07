use std::process::Command;

use crate::Check;

/// Group `git diff --name-only HEAD` output into the set of owning
/// crate names under `crates/<name>/...`. Paths outside `crates/` are
/// ignored. Result is sorted and deduplicated.
pub fn derive_changed_crates(changed: &[String]) -> Vec<String> {
    let mut set: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for path in changed {
        let parts: Vec<&str> = path.splitn(3, '/').collect();
        if parts.len() >= 2 && parts[0] == "crates" {
            set.insert(parts[1].to_string());
        }
    }
    set.into_iter().collect()
}

/// Build the `cargo-check` / `cargo-clippy` check sequence for the
/// given changed crates. The sequence is `cargo-check[c]` for every
/// crate followed by `cargo-clippy[c]` for every crate. When
/// `changed_crates` is empty, returns a single
/// `Check::skipped("cargo-check", "no changed Rust crates")` so the
/// report shape stays informative.
///
/// `runner` is invoked with `(name, prog, args)` for each entry that
/// would actually run. Tests pass a stub that records calls without
/// spawning processes; the binary passes its real `run` helper.
pub fn cargo_check_targets_with<F>(changed_crates: &[String], mut runner: F) -> Vec<Check>
where
    F: FnMut(&str, &str, &[&str]) -> Check,
{
    if changed_crates.is_empty() {
        return vec![Check::skipped("cargo-check", "no changed Rust crates")];
    }
    let mut checks = Vec::new();
    for c in changed_crates {
        checks.push(runner(
            &format!("cargo-check[{c}]"),
            "cargo",
            &["check", "-p", c, "--all-targets"],
        ));
    }
    for c in changed_crates {
        checks.push(runner(
            &format!("cargo-clippy[{c}]"),
            "cargo",
            &["clippy", "-p", c, "--all-targets", "--", "-D", "warnings"],
        ));
    }
    checks
}

/// Spawn a child process and capture its result as a `Check`. Used by
/// both `quality-fast` and `quality-mech` to drive cargo / bash subprocesses.
pub fn run(name: &str, prog: &str, args: &[&str]) -> Check {
    match Command::new(prog).args(args).output() {
        Ok(out) => Check {
            name: name.to_string(),
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        },
        Err(e) => Check {
            name: name.to_string(),
            ok: false,
            stdout: String::new(),
            stderr: format!("failed to spawn {prog}: {e}"),
        },
    }
}

/// Returns `true` when `line` is a cargo *status* line — the right-aligned
/// progress verbs cargo prints to stderr (`   Compiling serde v1.0.228`,
/// `    Checking foo v0.1`, `    Finished ...`). These start with leading
/// whitespace, a known verb, then a space. Real rustc/clippy diagnostics
/// (`error[E…]:`, `warning:`, `  --> file:line`, `  = note:`) never match —
/// they either start at column 0 or begin with a non-verb token.
fn is_cargo_status_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.len() == line.len() {
        // No leading whitespace → diagnostics start here, not a status line.
        return false;
    }
    // Build-progress verbs only. `Running`/`Doc-tests` are intentionally
    // excluded so `cargo test` binary-invocation context is preserved.
    const STATUS_VERBS: &[&str] = &[
        "Compiling",
        "Checking",
        "Finished",
        "Building",
        "Downloading",
        "Downloaded",
        "Updating",
        "Fresh",
        "Blocking",
        "Locking",
        "Adding",
        "Removing",
        "Installing",
        "Vendoring",
        "Documenting",
    ];
    STATUS_VERBS.iter().any(|verb| {
        trimmed
            .strip_prefix(verb)
            .is_some_and(|rest| rest.starts_with(' '))
    })
}

/// Drop cargo build-progress lines from captured command output, keeping
/// every actionable diagnostic line intact.
///
/// **Why this exists.** A failing `cargo clippy`/`cargo test` emits one
/// `   Compiling <crate>` line per dependency — often hundreds — to stderr,
/// with the actual `error:` lines at the very end. `quality-mech` captures
/// that whole log into its JSON report, which `reviewer-mechanical` then
/// head-truncates to a small byte budget before handing it to the coder as
/// rework feedback (`prompt::build_reviewer_combined`). The progress lines
/// crowd the diagnostics out of that budget, so the coder receives only
/// `Compiling …` noise and never sees what to fix — a structural cause of
/// the rework loop failing to converge on mechanical failures. Stripping the
/// status lines keeps the diagnostics within budget.
pub fn strip_cargo_progress(s: &str) -> String {
    s.lines()
        .filter(|line| !is_cargo_status_line(line))
        .collect::<Vec<_>>()
        .join("\n")
}
