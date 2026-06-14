//! `stream_claude` — invoke `claude -p`, mirror each stream-json line as a
//! structured trace event, tee to a transcript file, return the assistant's
//! final text. Lifted from `reviewer_claude_runner.rs` (EPIC #161 Wave 1.4)
//! when a second consumer (coder-claude-runner, Wave 1.2a) appeared.
//!
//! Wire-compatible with the bash `stream_claude` helper in `BASH_PRELUDE`:
//! same env (`HOME=/root`), same coreutils-`timeout(1)` wrapper, same
//! event shape (`{claude:<obj>}` for valid-JSON lines, `{claude_raw:<str>}`
//! for malformed ones), same transcript layout.
//!
//! [`Provider`] is co-located here as the LLM-provider enum used by the
//! claude streaming primitives: each variant selects the host binary that
//! `ac-verifier-runner` dispatches to (`ac-verifier`, `ac-verifier-gemini`,
//! `ac-verifier-openai-compat`).

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStderr, ChildStdout, Command, Stdio};
use std::thread::JoinHandle;

use serde_json::{json, Value};

use crate::trace::{emit_event, emit_infra_blocker, emit_tool_refused};

// ---------- shared helpers (consolidated from runner binaries, brief #213) ----------

/// Which AC verifier provider an `ac-verifier-runner` invocation runs.
///
/// Each variant maps 1:1 to a bind-mounted host binary on `PATH` inside the
/// container. The string returned by `binary_name` is used both for `Command`
/// dispatch and for human-readable msg prefixes in degradation events
/// (preserving the bash scripts' wording).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Claude,
    Gemini,
    /// Single OpenAI-compatible cheap-model verifier. Reads `CHEAP_MODEL_URL`,
    /// `CHEAP_MODEL_API_KEY`, and `CHEAP_MODEL` from the container env;
    /// vendor identity (xAI Grok, Mistral, …) is deployment config injected
    /// via `passthru_env` in the role JSON.
    OpenAiCompat,
}

impl Provider {
    pub fn binary_name(self) -> &'static str {
        match self {
            Provider::Claude => "ac-verifier",
            Provider::Gemini => "ac-verifier-gemini",
            Provider::OpenAiCompat => "ac-verifier-openai-compat",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "claude" => Some(Provider::Claude),
            "gemini" => Some(Provider::Gemini),
            "openai-compat" => Some(Provider::OpenAiCompat),
            _ => None,
        }
    }
}

const TRANSCRIPTS_DIR: &str = "/transcripts";

/// Failure modes for [`stream_claude`].
///
/// Both variants have the same caller obligation: emit a degradation event
/// and `done failed`. The split exists so callers can distinguish "claude
/// reported failure" (exit code in stderr) from "claude reported success
/// but the transcript is empty" (rootless podman subuid mismatch on
/// `/transcripts` — bash hit this regularly enough to warrant defence in
/// depth).
#[derive(Debug)]
pub enum StreamErr {
    /// `timeout(1) claude -p ...` exited non-zero, or the spawn itself
    /// failed. `exit_code` is `-1` for spawn / wait errors, otherwise the
    /// child's exit code (124 = timeout, 127 = command-not-found, etc.).
    /// `detail` is the tail of stderr (≤4 KiB).
    ClaudeFailed { exit_code: i32, detail: String },
    /// Child reported success, but the transcript file is missing or
    /// zero-byte. Almost always means tee/transcript bind-mount permissions
    /// rejected the write — surface explicitly so the operator sees the
    /// real failure mode rather than a downstream parse error.
    TranscriptEmpty { path: String },
    /// The in-stream permit fence killed the child: a write-tool line
    /// (including one from a spawned subagent) targeted a path outside the
    /// signed `fs:write` scope, and `enforce_scope` SIGKILLed the session.
    /// `tool` is the offending tool name (`Write` / `Edit`), `path` the
    /// out-of-scope target. Distinct from [`StreamErr::ClaudeFailed`] so the
    /// verdict carries the REAL cause — three briefs died as
    /// `claude_failed`+empty detail before this variant existed
    /// (docs/rca/brf_work_1762_converging_no_bump.md, #1777): the kill was
    /// invisible, the coder could never learn, and each rework round
    /// re-walked into the same fence.
    ScopeKilled { tool: String, path: String },
}

/// Spawn `timeout $CLAUDE_P_TIMEOUT claude -p --output-format stream-json
/// --verbose <prompt>`, mirror each stdout line as a structured event AND
/// append it to `/transcripts/<brief_id><suffix>.jsonl`. After the child
/// exits, parse the transcript for the assistant's final text.
///
/// `suffix` lets multiple claude calls within one brief co-exist
/// (e.g. `.coder` for the entrypoint, `.self-review` for an exitpoint
/// soft-fail call, `.reviewer` for the reviewer role).
///
/// Mirrors the bash `BASH_PRELUDE::stream_claude` helper bit-for-bit:
/// same env (`HOME=/root`), same `timeout(1)` wrapper, same wire shape,
/// same transcript layout. Used by reviewer-claude-runner and
/// coder-claude-runner (and any future role binary that needs a streamed
/// claude call).
///
/// On success, returns the assistant's final text. The reconstruction
/// prefers the `result`-typed line's `.result` field; falls back to the
/// concatenation of `assistant.message.content[].text` segments if no
/// `result` line is present.
pub fn stream_claude(
    brief_id: &str,
    suffix: &str,
    prompt: &str,
    allowed_tools: &[String],
) -> Result<String, StreamErr> {
    stream_claude_inner(brief_id, suffix, prompt, false, allowed_tools)
}

/// Variant for single-turn, large-prompt callers (reviewer-claude).
/// Writes the prompt to a temp file and uses `Stdio::from(File)` so
/// claude reads stdin from the file descriptor instead of receiving
/// the prompt as a CLI positional. Avoids E2BIG on large diffs
/// without breaking multi-turn agentic-loop semantics that the
/// positional path preserves for the coder runner.
pub fn stream_claude_via_stdin(
    brief_id: &str,
    suffix: &str,
    prompt: &str,
    allowed_tools: &[String],
) -> Result<String, StreamErr> {
    stream_claude_inner(brief_id, suffix, prompt, true, allowed_tools)
}

fn stream_claude_inner(
    brief_id: &str,
    suffix: &str,
    prompt: &str,
    via_stdin: bool,
    allowed_tools: &[String],
) -> Result<String, StreamErr> {
    let _ = fs::create_dir_all(TRANSCRIPTS_DIR);
    let transcript_path = format!("{TRANSCRIPTS_DIR}/{brief_id}{suffix}.jsonl");

    let mut transcript = open_transcript(&transcript_path)?;
    let timeout_secs = std::env::var("CLAUDE_P_TIMEOUT").unwrap_or_else(|_| "3600".into());

    let prompt_file_path = if via_stdin {
        Some(write_prompt_file(brief_id, suffix, prompt)?)
    } else {
        None
    };

    let SpawnedClaude {
        mut child,
        stdout,
        stderr_handle,
    } = spawn_subprocess(
        &timeout_secs,
        prompt,
        via_stdin,
        prompt_file_path.as_deref(),
        allowed_tools,
    )?;

    let scope_kill = stream_to_transcript(stdout, &mut transcript, &mut child);

    if let Some((tool, path)) = scope_kill {
        // The child's exit status is the SIGKILL we sent — reap it, but the
        // scope violation is the real error, not the exit code (#1777).
        let _ = verify_exit_and_non_empty(child, stderr_handle, &transcript_path);
        return Err(StreamErr::ScopeKilled { tool, path });
    }

    verify_exit_and_non_empty(child, stderr_handle, &transcript_path)?;

    Ok(reconstruct_assistant_text(&transcript_path))
}

/// Bundle returned by [`spawn_subprocess`] — the child process plus
/// the stdio handles the caller needs to drive the per-line trace
/// loop and the post-wait stderr tail.
struct SpawnedClaude {
    child: Child,
    stdout: ChildStdout,
    stderr_handle: Option<JoinHandle<String>>,
}

/// Spawn `timeout(1) claude -p ...` with stdout/stderr piped, attach
/// the appropriate stdin (file-backed when `prompt_file_path` is
/// `Some`, `/dev/null` otherwise), and start the stderr-tailer thread.
/// Returns the child plus the stdout reader and the tailer join
/// handle for the caller to drive.
fn spawn_subprocess(
    timeout_secs: &str,
    prompt: &str,
    via_stdin: bool,
    prompt_file_path: Option<&str>,
    allowed_tools: &[String],
) -> Result<SpawnedClaude, StreamErr> {
    let mut cmd = build_claude_command(timeout_secs, prompt, via_stdin, allowed_tools);
    attach_stdin(&mut cmd, prompt_file_path)?;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| StreamErr::ClaudeFailed {
        exit_code: -1,
        detail: format!("spawn timeout(1) claude -p: {e}"),
    })?;

    let stdout = child.stdout.take().ok_or_else(|| StreamErr::ClaudeFailed {
        exit_code: -1,
        detail: "piped stdout not connected to child".into(),
    })?;
    let stderr_handle = spawn_stderr_tailer(child.stderr.take());

    Ok(SpawnedClaude {
        child,
        stdout,
        stderr_handle,
    })
}

/// Drain `stdout` line-by-line: tee each line to the transcript file,
/// emit the structured trace event, emit a tool-refused event when
/// the line describes a refused tool-use, and break out of the loop
/// if `enforce_scope` killed the child for a permit violation —
/// returning the `(tool, path)` of that violation so the caller can
/// surface [`StreamErr::ScopeKilled`] instead of a cause-less
/// `claude_failed` (#1777). `None` means the stream drained without a
/// scope kill. The transcript write failure is intentionally
/// swallowed — the empty-file guard in [`verify_exit_and_non_empty`]
/// surfaces it post-wait (bash's defence-in-depth).
fn stream_to_transcript(
    stdout: ChildStdout,
    transcript: &mut fs::File,
    child: &mut Child,
) -> Option<(String, String)> {
    let reader = BufReader::new(stdout);
    let mut scope_kill = None;
    for line_result in reader.lines() {
        let Ok(line) = line_result else { break };
        if writeln!(transcript, "{line}").is_err() {
            // Transcript write failure is detected post-wait via the
            // empty-file guard in verify_exit_and_non_empty —
            // bash's defence-in-depth.
        }
        if let Some((tool, command)) = parse_tool_refusal(&line) {
            emit_tool_refused(&tool, command.as_deref());
        }
        if let Some(detail) = infra_blocker_signal(&line) {
            emit_infra_blocker(&detail);
        }
        emit_claude_line(&line);
        if let Some(kill) = enforce_scope(child, &line) {
            scope_kill = Some(kill);
            break;
        }
    }
    let _ = transcript.flush();
    scope_kill
}

/// Wait for the child, join the stderr tail, and check both halves
/// of the success contract: the child's exit code AND the transcript
/// file's size. A child that reports success but left an empty
/// transcript (rootless podman subuid mismatch on `/transcripts`)
/// surfaces as `StreamErr::TranscriptEmpty` so the operator sees the
/// real failure mode rather than a downstream parse error.
fn verify_exit_and_non_empty(
    mut child: Child,
    stderr_handle: Option<JoinHandle<String>>,
    transcript_path: &str,
) -> Result<(), StreamErr> {
    let status = child.wait().map_err(|e| StreamErr::ClaudeFailed {
        exit_code: -1,
        detail: format!("wait child: {e}"),
    })?;
    let stderr_tail = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    let exit_code = status.code().unwrap_or(-1);
    if !status.success() {
        return Err(StreamErr::ClaudeFailed {
            exit_code,
            detail: stderr_tail,
        });
    }

    let meta = fs::metadata(transcript_path).map_err(|e| StreamErr::ClaudeFailed {
        exit_code,
        detail: format!("stat transcript {transcript_path}: {e}"),
    })?;
    if meta.len() == 0 {
        return Err(StreamErr::TranscriptEmpty {
            path: transcript_path.to_string(),
        });
    }
    Ok(())
}

/// Truncate-open the transcript file at `path`. Mirrors the bash helper's
/// `>` redirection: create if missing, truncate if present.
fn open_transcript(path: &str) -> Result<fs::File, StreamErr> {
    fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .map_err(|e| StreamErr::ClaudeFailed {
            exit_code: -1,
            detail: format!("open transcript {path}: {e}"),
        })
}

/// Write the prompt to a stable per-(brief,suffix) `/tmp` file for the
/// `via_stdin` path. Big diffs (#495 beta-b reviewer prompt ~241KB) push
/// ARG_MAX on positional, so file-backed stdin is the escape hatch.
/// File-backed stdin (Stdio::from(File)) matches shell `claude -p < file.txt`
/// semantics — the OS handles the close on full read, no premature EOF on
/// a pipe buffer.
///
/// Positional is preserved for multi-turn agentic-loop callers
/// (coder-claude-runner): with positional, claude treats the arg as
/// "the whole task, work autonomously"; with stdin, claude appears to
/// read once and exit the agentic loop earlier (observed empirically in
/// beta-a v5/v6).
fn write_prompt_file(brief_id: &str, suffix: &str, prompt: &str) -> Result<String, StreamErr> {
    let path = format!("/tmp/claude-prompt-{brief_id}{suffix}.txt");
    fs::write(&path, prompt).map_err(|e| StreamErr::ClaudeFailed {
        exit_code: -1,
        detail: format!("write prompt file {path}: {e}"),
    })?;
    Ok(path)
}

/// Build the `timeout $CLAUDE_P_TIMEOUT claude -p --output-format
/// stream-json --verbose [--allowedTools <pattern>...] [prompt]` command
/// with `HOME=/root`. The positional `prompt` is only appended when
/// `via_stdin` is false; the stdin path passes the prompt through
/// file-backed stdin instead.
///
/// `allowed_tools` carries the role's `AgentRole.allowed_tools` patterns
/// passed through the work-permit (see `specs/concepts/allowed_tools.md
/// ## AllowedTools`). When non-empty, each pattern is appended after
/// `--allowedTools` as a separate argv entry. The claude CLI fences tool
/// invocations against the resulting union of these patterns and the
/// container-mounted `~/.claude/settings.json::permissions.allow` — the
/// per-role list is the structural fence the container-wide `Bash(*)`
/// must not override; missing this thread-through neuters the fence and
/// permits compile-driven discovery (the regression #1195 closes).
///
/// Pub so unit tests in the peer `tests/` directory can inspect the
/// resulting argv via `Command::get_args` and prove the `--allowedTools`
/// argv-thread holds. The function has no side-effects beyond
/// constructing a `Command` value — the spawn is the caller's
/// responsibility.
pub fn build_claude_command(
    timeout_secs: &str,
    prompt: &str,
    via_stdin: bool,
    allowed_tools: &[String],
) -> Command {
    let mut cmd = Command::new("timeout");
    cmd.arg(timeout_secs)
        .arg("claude")
        .arg("-p")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose");
    // Emit `--allowedTools` ONCE with all patterns comma-joined into a
    // single argv slot. Per `claude --help`:
    //
    //     --allowedTools, --allowed-tools <tools...>
    //         Comma or space-separated list of tool names to allow
    //         (e.g. "Bash(git *) Edit")
    //
    // The `<tools...>` notation is variadic — passing multiple unquoted
    // patterns (whether as one `--allowedTools p1 p2 p3` block OR as
    // repeated paired flags `--allowedTools p1 --allowedTools p2 ...`)
    // makes the LAST variadic capture greedily consume the trailing
    // positional prompt, surfacing as `Error: Input must be provided
    // either through stdin or as a prompt argument when using --print`.
    // Incident timeline:
    //   - 2026-05-26 10:49Z (brf_work_1152b_v1): variadic block →
    //     prompt consumed.
    //   - 2026-05-26 11:07Z (brf_work_1152b_v2): paired flags → STILL
    //     prompt consumed (each --allowedTools <tools...> is variadic
    //     too; the LAST one captures the prompt).
    // Comma-joined single-arg pins the value to one argv slot, leaving
    // the positional prompt unambiguous. Patterns themselves do not
    // contain commas (the grammar is `Tool(<expr>)` where `<expr>` may
    // include spaces / parens / globs but no commas).
    if !allowed_tools.is_empty() {
        cmd.arg("--allowedTools");
        cmd.arg(allowed_tools.join(","));
    }
    if !via_stdin {
        // `--` terminates flag parsing so the positional `prompt` cannot
        // be swallowed by `--allowedTools <tools...>` greedy variadic
        // capture, even when no `--allowedTools` is present in this
        // particular invocation. Empirical: comma-joined single-arg
        // `--allowedTools "p1,p2,..."` followed by an unguarded
        // positional STILL hit `Error: Input must be provided either
        // through stdin or as a prompt argument when using --print`
        // (incident 2026-05-26 11:17Z, brf_work_1152b_v3). The `--`
        // separator closes the parser-state escape per POSIX argv
        // convention and the claude CLI honors it.
        cmd.arg("--").arg(prompt);
    }
    cmd.env("HOME", "/root");
    cmd
}

/// Wire `cmd`'s stdin to either the prompt-file path (when `prompt_file_path`
/// is `Some`) or `/dev/null` (when `None`). Open failure on the prompt file
/// surfaces as a `ClaudeFailed` with `exit_code: -1`.
fn attach_stdin(cmd: &mut Command, prompt_file_path: Option<&str>) -> Result<(), StreamErr> {
    let Some(path) = prompt_file_path else {
        cmd.stdin(Stdio::null());
        return Ok(());
    };
    let file = fs::File::open(path).map_err(|e| StreamErr::ClaudeFailed {
        exit_code: -1,
        detail: format!("open prompt file {path}: {e}"),
    })?;
    cmd.stdin(Stdio::from(file));
    Ok(())
}

/// Spawn a thread that drains `stderr` into a 4 KiB rolling tail. Returns
/// `None` when `stderr` is `None` (caller never piped it). Mirrors bash's
/// `tail -c 4096` semantics — keep only the last 4 KiB so a chatty claude
/// can't blow up memory.
fn spawn_stderr_tailer(stderr: Option<ChildStderr>) -> Option<JoinHandle<String>> {
    stderr.map(|mut s| {
        std::thread::spawn(move || {
            let mut tail = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => tail.extend_from_slice(&buf[..n]),
                }
            }
            if tail.len() > 4096 {
                let cut = tail.len() - 4096;
                tail.drain(..cut);
            }
            String::from_utf8_lossy(&tail).into_owned()
        })
    })
}

/// If a work-permit is active AND `line` describes a tool-use that escapes
/// its `fs:write` scope, emit a `tool_refused` event, kill `child`, and
/// return `true` so the caller breaks out of the read loop. Returns `false`
/// otherwise (no permit, or permit but line is in scope).
fn enforce_scope(child: &mut Child, line: &str) -> Option<(String, String)> {
    let p = crate::sandbox::permit()?;
    let (tool, path) = scope_violation(p, line)?;
    emit_tool_refused(&tool, Some(&path));
    let _ = child.kill();
    Some((tool, path))
}

fn emit_claude_line(line: &str) {
    if let Ok(parsed) = serde_json::from_str::<Value>(line) {
        // `claude -p --output-format stream-json` interleaves CLI session
        // telemetry — `{"type":"system",...}` lines such as the
        // `subtype:"thinking_tokens"` counter emitted continuously while the
        // model thinks, and the one-shot `subtype:"init"`. These are not
        // agent trace events; mirroring them floods every brief's trace
        // stream (and the dashboard) with non-actionable noise and starves
        // the watchdog's "forward progress" signal. The line is still
        // persisted to the transcript by the caller (`stream_to_transcript`);
        // it is only suppressed from trace emission here.
        if parsed.get("type").and_then(Value::as_str) == Some("system") {
            return;
        }
        emit_event(json!({"claude": parsed}));
    } else {
        emit_event(json!({"claude_raw": line}));
    }
}

/// JSON-strict parse of a single `claude -p --output-format stream-json`
/// transcript line for a tool-refusal signal. Returns `Some((tool,
/// command))` only when the line is a JSON object that carries a
/// canonical refusal shape:
///
/// - top-level `"type":"tool_use_denied"`, OR
/// - top-level `"permission_denied":true`
///
/// `tool` is taken from the top-level `"tool"` field; `command` from the
/// top-level `"command"` field when present (e.g. the Bash command line),
/// `None` otherwise. Returns `None` for non-JSON, non-object, or
/// ambiguous lines — substring-only matches do NOT count.
fn parse_tool_refusal(line: &str) -> Option<(String, Option<String>)> {
    let v: Value = serde_json::from_str(line).ok()?;
    if !v.is_object() {
        return None;
    }
    let is_refusal = v.get("type").and_then(Value::as_str) == Some("tool_use_denied")
        || v.get("permission_denied").and_then(Value::as_bool) == Some(true);
    if !is_refusal {
        return None;
    }
    let tool = v.get("tool").and_then(Value::as_str)?.to_string();
    let command = v.get("command").and_then(Value::as_str).map(str::to_string);
    Some((tool, command))
}

/// Scope-enforce one `claude -p --output-format stream-json` line against
/// `permit`'s `fs:write` scope. Pure (no I/O).
///
/// Returns `None` unless `line` is a JSON object whose top-level `type`
/// equals `"assistant"` and whose `message.content` is an array. For each
/// `content` element whose `type` equals `"tool_use"`, reads its `name`
/// (string) and `input` (object); a block whose `input.file_path` is
/// missing is skipped. A claude `tool_use` names the tool in PascalCase
/// (`Write`, `Edit`) and carries the target path in `input.file_path`,
/// whereas [`orchestrator_types::check_permit_scope`] expects a lowercased
/// tool name and reads the path from an `args` field named `path`. This fn
/// performs that translation — lowercase the name, rewrap the path as
/// `{"path": <file_path>}` — before delegating the decision. On the FIRST
/// block whose `check_permit_scope` returns `Err`, returns
/// `Some((name_as_emitted_by_claude, file_path))` (original-case tool name).
/// Returns `None` when every `tool_use` is in scope (or there are none).
///
/// Tool-NAME bounding stays with `claude --allowedTools`; this enforces
/// only the `fs:write` PATH scope `--allowedTools` cannot express.
pub fn scope_violation(
    permit: &orchestrator_types::WorkPermit,
    line: &str,
) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v.get("type").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    let content = v.pointer("/message/content").and_then(Value::as_array)?;
    for block in content {
        if block.get("type").and_then(Value::as_str) != Some("tool_use") {
            continue;
        }
        let Some(name) = block.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(input) = block.get("input").and_then(Value::as_object) else {
            continue;
        };
        let Some(file_path) = input.get("file_path").and_then(Value::as_str) else {
            continue;
        };
        let lowered = name.to_lowercase();
        let args = json!({ "path": file_path });
        if orchestrator_types::check_permit_scope(permit, &lowered, &args).is_err() {
            return Some((name.to_string(), file_path.to_string()));
        }
    }
    None
}

const INFRA_BLOCKER_SENTINEL: &str = "<<AGENTRY_INFRA_BLOCKER>>";

/// If `line` is an `assistant` JSONL event whose text content contains a line
/// that, trimmed, STARTS WITH the exact sentinel `<<AGENTRY_INFRA_BLOCKER>>`,
/// return the trailing one-line detail (trimmed). The line-START anchor is
/// load-bearing: it must NOT match the sentinel echoed mid-sentence while the
/// agent reasons about it (the prompt text itself names the sentinel).
/// Short-circuits on the first matching line; `None` otherwise.
pub fn infra_blocker_signal(line: &str) -> Option<String> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v.get("type").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    let content = v.pointer("/message/content").and_then(Value::as_array)?;
    for block in content {
        if block.get("type").and_then(Value::as_str) != Some("text") {
            continue;
        }
        let Some(text) = block.get("text").and_then(Value::as_str) else {
            continue;
        };
        if let Some(detail) = find_sentinel_in_text(text) {
            return Some(detail);
        }
    }
    None
}

/// Search `text` line by line for `INFRA_BLOCKER_SENTINEL` at the start of a
/// trimmed line. Returns the detail string that follows the sentinel (trimmed),
/// or `None` when the sentinel is absent.
fn find_sentinel_in_text(text: &str) -> Option<String> {
    for text_line in text.lines() {
        if let Some(rest) = text_line.trim().strip_prefix(INFRA_BLOCKER_SENTINEL) {
            return Some(rest.trim().to_string());
        }
    }
    None
}

/// Pure JSONL parse: prefer the `result` event's `.result` field; if missing,
/// concatenate `assistant.message.content[].text` segments. Accepts an
/// in-memory JSONL string so tests can drive it with fixture strings without
/// filesystem setup (pub because `tests/claude_*.rs` needs direct access).
pub fn reconstruct_assistant_text_from_jsonl(jsonl: &str) -> String {
    let mut result_field: Option<String> = None;
    let mut assistant_chunks: Vec<String> = Vec::new();
    for line in jsonl.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match v.get("type").and_then(Value::as_str) {
            Some("result") => {
                if let Some(r) = v.get("result").and_then(Value::as_str) {
                    result_field = Some(r.to_string());
                }
            }
            Some("assistant") => append_assistant_text_chunks(&v, &mut assistant_chunks),
            _ => {}
        }
    }
    result_field.unwrap_or_else(|| assistant_chunks.join(""))
}

/// Walk the transcript, prefer the `result` event's `.result` field; if
/// missing, concatenate `assistant.message.content[].text` segments. Bash
/// behaviour was identical (and the latter fallback was added in PR #129
/// to avoid `tail -1` truncating multi-line JSON).
fn reconstruct_assistant_text(transcript_path: &str) -> String {
    let Ok(s) = fs::read_to_string(transcript_path) else {
        return String::new();
    };
    reconstruct_assistant_text_from_jsonl(&s)
}

/// Append every `{"type":"text","text":...}` block in `v.message.content`
/// to `out`. No-op when `v` lacks an array at `/message/content` or when
/// individual blocks are not text-typed. Pure (no I/O).
fn append_assistant_text_chunks(v: &Value, out: &mut Vec<String>) {
    let Some(arr) = v.pointer("/message/content").and_then(Value::as_array) else {
        return;
    };
    for c in arr {
        if c.get("type").and_then(Value::as_str) != Some("text") {
            continue;
        }
        let Some(t) = c.get("text").and_then(Value::as_str) else {
            continue;
        };
        out.push(t.to_string());
    }
}
