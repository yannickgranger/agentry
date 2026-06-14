//! Canonical ra-query invocation helper.
//!
//! Single location that calls `Command::new("ra-query")`. Every binary that
//! needs ra-query output imports from here instead of spawning its own
//! subprocess. See `specs/concepts/ra_query.md` for the bounded-context spec.

use std::io;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

/// Zero-sized marker. All methods are associated functions; no per-instance
/// state since ra-query is invoked fresh on every call.
pub struct RaQueryClient;

/// The subcommands the helper can invoke. Each variant maps to its CLI arg
/// string via `as_str()`. Names mirror `FenceKind` variants in
/// `specs/concepts/reviewer_fence.md ## FenceKind` where applicable.
pub enum RaQuerySubcommand {
    /// `ra-query callers` — caller-graph query.
    Callers,
    /// `ra-query unwraps` — unwrap/expect site enumeration.
    Unwraps,
    /// `ra-query complexity` — per-function cognitive complexity.
    Complexity,
    /// `ra-query clones` — clone-call enumeration.
    Clones,
    /// `ra-query pub-surface` — workspace pub-item surface listing.
    PubSurface,
    /// `ra-query crate-health` — reserved for future auditor health stage.
    CrateHealth,
}

impl RaQuerySubcommand {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Callers => "callers",
            Self::Unwraps => "unwraps",
            Self::Complexity => "complexity",
            Self::Clones => "clones",
            Self::PubSurface => "pub-surface",
            Self::CrateHealth => "crate-health",
        }
    }
}

/// Rich result enum for a ra-query invocation. Replaces the old per-binary
/// `Option<Value>` returns that conflated three distinct failure modes.
///
/// - `Ok(T)` — subprocess exited zero, stdout parsed as valid JSON.
/// - `BinaryMissing` — `io::ErrorKind::NotFound` on spawn; degrade-open.
/// - `ProcessFailed { stderr }` — subprocess exited non-zero.
/// - `MalformedJson { detail }` — subprocess exited zero, stdout not JSON.
pub enum RaQueryOutcome<T> {
    Ok(T),
    BinaryMissing,
    ProcessFailed { stderr: String },
    MalformedJson { detail: String },
}

/// The two fully-qualified callee qnames counted by the `quality-fast
/// ra-query-coverage` metric. Each entry is the canonical Rust path
/// to a method whose call coverage the metric tracks.
/// (per specs/concepts/ra_query.md ## CoverageMetric)
pub const RA_QUERY_CALLEE_QNAMES: &[&str] = &[
    "coder_precommit::ra_query::RaQueryClient::capture",
    "coder_precommit::ra_query::RaQueryClient::is_available",
];

/// JSON output shape emitted by `quality-fast ra-query-coverage` to stdout.
/// Defined here as the canonical type; serialized in quality-fast/main.rs.
/// (per specs/concepts/ra_query.md ## CoverageMetric)
pub struct CoverageMetric {
    /// `.cfdb/queries/*.cypher` count plus `FenceKind` variant count.
    pub total_rules: usize,
    /// Distinct workspace callers of the two canonical `RaQueryClient` methods.
    pub ra_query_consumers: usize,
}

impl RaQueryClient {
    /// True iff `ra-query --version` exits zero. Callers use this before
    /// performing work that would otherwise degrade-open on `BinaryMissing`.
    /// Mirrors the old per-binary `which_on_path("ra-query")` pattern.
    pub fn is_available() -> bool {
        Command::new("ra-query")
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    /// One batched `callers` invocation over `positions` (`file:line:col`
    /// strings, col != 0 — callers exclude unresolvable positions before
    /// calling). Returns per-position caller counts in input order — the
    /// canonical batch-callers resolve per `specs/concepts/ra_query.md
    /// ## RaQueryClient`. `None` for a position whose result entry has no
    /// recognisable callers shape; consumers map it per their own degrade
    /// semantics. Empty `positions` short-circuits to `Ok(vec![])` without
    /// spawning.
    pub fn callers_batch_counts(
        positions: &[String],
        workspace: &str,
    ) -> RaQueryOutcome<Vec<Option<usize>>> {
        if positions.is_empty() {
            return RaQueryOutcome::Ok(Vec::new());
        }
        let mut args: Vec<&str> = positions.iter().map(String::as_str).collect();
        args.extend_from_slice(&["-p", workspace, "--format", "json"]);
        match Self::capture(RaQuerySubcommand::Callers, &args) {
            RaQueryOutcome::Ok(v) => Self::parse_batch_callers(&v, positions.len()),
            RaQueryOutcome::BinaryMissing => RaQueryOutcome::BinaryMissing,
            RaQueryOutcome::ProcessFailed { stderr } => RaQueryOutcome::ProcessFailed { stderr },
            RaQueryOutcome::MalformedJson { detail } => RaQueryOutcome::MalformedJson { detail },
        }
    }

    /// The canonical batch-callers parse (`specs/concepts/ra_query.md
    /// ## RaQueryClient`): a single-position response is a bare
    /// `CallersResult` object; a multi-position response is a JSON array of
    /// `CallersResult` objects in input order. Result-count must equal
    /// query-count — a mismatch is `MalformedJson`, never a silent zip.
    /// Re-implementing this mapping at a call site is a duplication defect.
    pub fn parse_batch_callers(
        v: &Value,
        query_count: usize,
    ) -> RaQueryOutcome<Vec<Option<usize>>> {
        if query_count == 1 {
            return RaQueryOutcome::Ok(vec![Self::callers_count_from_result(v)]);
        }
        let Some(arr) = v.as_array() else {
            return RaQueryOutcome::MalformedJson {
                detail: "expected JSON array for multi-position callers batch".into(),
            };
        };
        if arr.len() != query_count {
            return RaQueryOutcome::MalformedJson {
                detail: format!(
                    "callers batch result count {} != query count {query_count}",
                    arr.len()
                ),
            };
        }
        RaQueryOutcome::Ok(arr.iter().map(Self::callers_count_from_result).collect())
    }

    /// Caller count from a single `CallersResult` value: the standard
    /// `{"callers": [...]}` shape, or a bare JSON array. `None` when the
    /// shape is unrecognised.
    pub fn callers_count_from_result(v: &Value) -> Option<usize> {
        v.get("callers")
            .and_then(Value::as_array)
            .map(|a| a.len())
            .or_else(|| v.as_array().map(|a| a.len()))
    }

    /// Spawn `ra-query <subcommand> <args…>`, capture stdout, parse as JSON.
    /// Returns `BinaryMissing` on `NotFound`, `ProcessFailed` on non-zero
    /// exit (capturing stderr), `MalformedJson` on parse failure.
    pub fn capture(sub: RaQuerySubcommand, args: &[&str]) -> RaQueryOutcome<Value> {
        let mut cmd = Command::new("ra-query");
        cmd.arg(sub.as_str());
        cmd.args(args);
        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        let out = match cmd.output() {
            Ok(o) => o,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return RaQueryOutcome::BinaryMissing;
            }
            Err(e) => {
                return RaQueryOutcome::ProcessFailed {
                    stderr: e.to_string(),
                };
            }
        };
        if !out.status.success() {
            return RaQueryOutcome::ProcessFailed {
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            };
        }
        match serde_json::from_slice(&out.stdout) {
            Ok(v) => RaQueryOutcome::Ok(v),
            Err(e) => RaQueryOutcome::MalformedJson {
                detail: e.to_string(),
            },
        }
    }

    /// Resolve caller counts for `positions` via the per-brief ra-query sidecar's
    /// MCP `ra_query_callers` tool (one HTTP POST per position). The sidecar
    /// already holds a loaded workspace index, so each call is cheap.
    ///
    /// Mirrors `callers_batch_counts` in semantics:
    /// - Empty `positions` short-circuits to `Ok(vec![])` without HTTP.
    /// - `BinaryMissing` — sidecar unreachable on the **first** position (connect /
    ///   timeout error); caller degrades-open.
    /// - Per-position HTTP, response, or JSON errors after the first call absorb to
    ///   `Some(1)` ("has callers") — a substrate hiccup must never produce a
    ///   false zero-callers finding (per precommit_callers_gate.md ## GateDecision).
    /// - `ProcessFailed` — reqwest client build failed (rare infra fault).
    /// - `Ok(counts)` — per-position counts in input order; `None` for a position
    ///   whose MCP response has no recognisable callers shape.
    pub fn callers_batch_counts_via_sidecar(
        positions: &[String],
        workspace: &str,
        sidecar_url: &str,
    ) -> RaQueryOutcome<Vec<Option<usize>>> {
        if positions.is_empty() {
            return RaQueryOutcome::Ok(Vec::new());
        }
        let client = match reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(30))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                return RaQueryOutcome::ProcessFailed {
                    stderr: format!("sidecar reqwest client: {e}"),
                };
            }
        };
        let mut results = Vec::with_capacity(positions.len());
        for (idx, pos) in positions.iter().enumerate() {
            match sidecar_callers_one(&client, sidecar_url, pos, workspace) {
                Ok(count) => results.push(count),
                Err(is_connect) if is_connect && idx == 0 => {
                    return RaQueryOutcome::BinaryMissing;
                }
                Err(_) => results.push(Some(1)),
            }
        }
        RaQueryOutcome::Ok(results)
    }
}

/// Issue one MCP `tools/call` for `ra_query_callers` at `position` (`file:line:col`)
/// against `sidecar_url`. Returns `Ok(count)` on success, `Err(true)` on
/// connect/timeout (sidecar unreachable), `Err(false)` on any other error
/// (absorbed as "has callers" by the caller).
fn sidecar_callers_one(
    client: &reqwest::blocking::Client,
    sidecar_url: &str,
    position: &str,
    workspace: &str,
) -> Result<Option<usize>, bool> {
    let (file, line, col) = match parse_position_str(position) {
        Some(t) => t,
        None => return Err(false),
    };
    let request = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "ra_query_callers",
            "arguments": {
                "file": file,
                "line": line,
                "col": col,
                "project": workspace,
            }
        }
    });
    let resp = match client
        .post(sidecar_url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&request)
        .send()
    {
        Ok(r) => r,
        Err(e) => return Err(e.is_connect() || e.is_timeout()),
    };
    if !resp.status().is_success() {
        return Err(false);
    }
    let body = match resp.text() {
        Ok(b) => b,
        Err(_) => return Err(false),
    };
    let json_str = extract_json_from_mcp_body(&body);
    let v: Value = match serde_json::from_str(json_str) {
        Ok(v) => v,
        Err(_) => return Err(false),
    };
    Ok(callers_count_from_mcp_response(&v))
}

/// Parse a `file:line:col` position string (the absolute-path form used by
/// `callers_batch_counts`). Splits from the right so the Linux file path
/// (which never contains `:`) is extracted cleanly.
fn parse_position_str(pos: &str) -> Option<(&str, u32, u32)> {
    let (rest, col_s) = pos.rsplit_once(':')?;
    let (file, line_s) = rest.rsplit_once(':')?;
    let line = line_s.parse::<u32>().ok()?;
    let col = col_s.parse::<u32>().ok()?;
    Some((file, line, col))
}

/// Extract the JSON payload from an MCP HTTP response body. Handles both
/// plain JSON (`application/json`) and SSE (`text/event-stream`) formats:
/// for SSE, returns the first non-empty `data:` line that is not `[DONE]`.
fn extract_json_from_mcp_body(body: &str) -> &str {
    for line in body.lines() {
        if let Some(json) = line.strip_prefix("data: ") {
            let trimmed = json.trim();
            if !trimmed.is_empty() && trimmed != "[DONE]" {
                return trimmed;
            }
        }
    }
    body
}

/// Extract a caller count from an MCP `tools/call` response value. The MCP
/// response carries the tool output as a JSON string in
/// `result.content[0].text`; that string is the same `CallersResult` JSON
/// that `callers_count_from_result` understands.
fn callers_count_from_mcp_response(v: &Value) -> Option<usize> {
    let text = v
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)?;
    let tool_result: Value = serde_json::from_str(text).ok()?;
    RaQueryClient::callers_count_from_result(&tool_result)
}
