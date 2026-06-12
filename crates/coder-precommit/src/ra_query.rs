//! Canonical ra-query invocation helper.
//!
//! Single location that calls `Command::new("ra-query")`. Every binary that
//! needs ra-query output imports from here instead of spawning its own
//! subprocess. See `specs/concepts/ra_query.md` for the bounded-context spec.

use std::io;
use std::process::{Command, Stdio};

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
}
