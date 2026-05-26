//! Public-surface tests for `agentry_role_runtime::claude`.
//!
//! `build_claude_command` is the pure constructor for the `timeout(1) claude -p`
//! argv. It is exposed pub for these tests so the `--allowedTools <pattern>...`
//! threading (#1195) is verifiable without spawning the claude binary. The
//! related `stream_claude` / `stream_claude_via_stdin` entry points spawn
//! the subprocess and so still cannot be exercised in unit tests without the
//! CLI on PATH — their threading is covered transitively by these argv
//! assertions plus the in-bin caller wiring.

use agentry_role_runtime::claude::build_claude_command;
use std::ffi::OsStr;

fn collect_args(cmd: &std::process::Command) -> Vec<String> {
    cmd.get_args()
        .map(OsStr::to_string_lossy)
        .map(|s| s.into_owned())
        .collect()
}

#[test]
fn build_command_without_allowed_tools_omits_flag() {
    let cmd = build_claude_command("3600", "prompt-text", false, &[]);
    let args = collect_args(&cmd);
    assert!(
        !args.iter().any(|a| a == "--allowedTools"),
        "empty allowed_tools should not introduce --allowedTools (#1195); got {args:?}"
    );
    // Sanity: the positional prompt is still present in the non-stdin path.
    assert!(args.contains(&"prompt-text".to_string()));
}

#[test]
fn build_command_with_allowed_tools_emits_single_comma_joined_arg() {
    // Comma-joined single-arg shape (`--allowedTools "p1,p2,p3"`) — NOT
    // variadic (`--allowedTools p1 p2 p3`) and NOT paired (`--allowedTools
    // p1 --allowedTools p2 ...`). Both prior shapes leave a trailing
    // `--allowedTools <tools...>` whose greedy variadic capture consumes
    // the positional prompt, surfacing `Error: Input must be provided
    // either through stdin or as a prompt argument when using --print`
    // (incidents 2026-05-26 10:49Z + 11:07Z). Per `claude --help`,
    // `--allowedTools, --allowed-tools <tools...>` accepts comma-OR-space
    // -separated values; comma-join pins the value to one argv slot, so
    // the positional prompt that follows is unambiguous.
    let allowed = vec![
        "Read".to_string(),
        "Bash(quality-fast:*)".to_string(),
        "Bash(git status:*)".to_string(),
    ];
    let cmd = build_claude_command("3600", "prompt-text", false, &allowed);
    let args = collect_args(&cmd);
    let flag_positions: Vec<usize> = args
        .iter()
        .enumerate()
        .filter(|(_, a)| *a == "--allowedTools")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        flag_positions.len(),
        1,
        "expected EXACTLY one --allowedTools (comma-joined value); got {args:?}"
    );
    assert_eq!(
        args.get(flag_positions[0] + 1).map(String::as_str),
        Some("Read,Bash(quality-fast:*),Bash(git status:*)"),
    );
    // Positional prompt MUST follow as its own argv slot.
    assert!(
        args.contains(&"prompt-text".to_string()),
        "positional prompt must survive --allowedTools emission; got {args:?}"
    );
}

#[test]
fn build_command_via_stdin_omits_positional_prompt() {
    let allowed = vec!["Read".to_string(), "Bash(quality-fast:*)".to_string()];
    let cmd = build_claude_command("3600", "prompt-text", true, &allowed);
    let args = collect_args(&cmd);
    assert!(
        !args.contains(&"prompt-text".to_string()),
        "via_stdin path must not append the prompt positionally; got {args:?}"
    );
    // --allowedTools still wires through on the stdin path with comma-join.
    let idx = args
        .iter()
        .position(|a| a == "--allowedTools")
        .expect("--allowedTools must be present on the stdin path too (#1195)");
    assert_eq!(
        args.get(idx + 1).map(String::as_str),
        Some("Read,Bash(quality-fast:*)")
    );
}

#[test]
fn build_command_preserves_base_argv_shape() {
    // Regression guard: the front of the argv must remain
    // `<timeout_secs> claude -p --output-format stream-json --verbose ...`
    // so the bash-prelude wire shape (per claude.rs //! preamble) holds.
    let cmd = build_claude_command("3600", "prompt-text", false, &[]);
    let args = collect_args(&cmd);
    assert_eq!(args.first().map(String::as_str), Some("3600"));
    assert_eq!(args.get(1).map(String::as_str), Some("claude"));
    assert_eq!(args.get(2).map(String::as_str), Some("-p"));
    assert_eq!(args.get(3).map(String::as_str), Some("--output-format"));
    assert_eq!(args.get(4).map(String::as_str), Some("stream-json"));
    assert_eq!(args.get(5).map(String::as_str), Some("--verbose"));
}
