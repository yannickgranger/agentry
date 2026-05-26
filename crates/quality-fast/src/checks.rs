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
