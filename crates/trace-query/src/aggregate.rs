use std::fs;

use crate::TraceMetric;

const TRANSCRIPTS_DIR: &str = "/transcripts";

/// Fold the three data sources for `brief_id` into a `TraceMetric`.
///
/// Best-effort: an unreachable source contributes zero to its fields.
/// Returns `Err` only when the call cannot produce even a partial
/// result (which today is never — every source is guarded individually).
pub fn aggregate(brief_id: &str, redis: &mut redis::Connection) -> anyhow::Result<TraceMetric> {
    use crate::compute::{count_compile_cycles, count_reads_before_first_edit, count_refusals};

    let mut metric = TraceMetric {
        brief_id: brief_id.to_string(),
        ..TraceMetric::default()
    };

    if let Ok(events) = read_trace_stream(brief_id, redis) {
        metric.compile_cycles = count_compile_cycles(&events);
        metric.reads_before_first_edit = count_reads_before_first_edit(&events);
        metric.refusal_count = count_refusals(&events);
    }

    let transcript = format!("{TRANSCRIPTS_DIR}/{brief_id}.jsonl");
    if let Ok(body) = fs::read_to_string(&transcript) {
        metric.wall_seconds = wall_seconds_from_transcript(&body);
        // lines_changed left at 0 for v1 — transcript line-count
        // deltas require parsing tool-result payloads in a way that
        // is not yet stable across claude versions.
    }

    // verb_citation_density left at 0.0 for v1 — the brief payload's
    // verb list is not yet wired into the audit log shape used by all
    // roles. Reading the audit log is still attempted so a future
    // implementation can evolve the field without changing the
    // aggregate signature.
    let _ = read_audit_log(brief_id, redis);

    Ok(metric)
}

/// XRANGE the brief's trace stream and pull out each entry's `event`
/// field as a parsed JSON value. Empty streams return an empty Vec.
fn read_trace_stream(
    brief_id: &str,
    conn: &mut redis::Connection,
) -> anyhow::Result<Vec<serde_json::Value>> {
    let stream_key = format!("agentry:brief:{brief_id}:trace");
    // XRANGE returns a 2D array: each top-level element is `[id, [field1,
    // val1, field2, val2, ...]]`. We walk the redis::Value shape directly
    // rather than typing the response as `redis::streams::StreamRangeReply`
    // so this file doesn't import from `redis::streams::*` per the
    // `arch-ban-redis-streams-in-application` fence — this crate is a
    // standalone read-only query tool with no orchestrator-infra dep.
    let reply: redis::Value = redis::cmd("XRANGE")
        .arg(&stream_key)
        .arg("-")
        .arg("+")
        .query(conn)?;
    let entries = match reply {
        redis::Value::Array(arr) => arr,
        _ => return Ok(Vec::new()),
    };
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let redis::Value::Array(parts) = entry else {
            continue;
        };
        let Some(fields_value) = parts.get(1) else {
            continue;
        };
        let redis::Value::Array(field_pairs) = fields_value else {
            continue;
        };
        let mut event_body: Option<String> = None;
        let mut i = 0;
        while i + 1 < field_pairs.len() {
            let field_name = field_pairs.get(i).and_then(redis_value_as_str);
            let field_val = field_pairs.get(i + 1).and_then(redis_value_as_str);
            if field_name.as_deref() == Some("event") {
                event_body = field_val;
                break;
            }
            i += 2;
        }
        if let Some(body) = event_body {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                out.push(v);
            }
        }
    }
    Ok(out)
}

/// LRANGE the brief's tool-call audit log. Stored as a Redis list of
/// JSON-encoded strings, one per tool call, in append order.
fn read_audit_log(
    brief_id: &str,
    conn: &mut redis::Connection,
) -> anyhow::Result<Vec<serde_json::Value>> {
    let key = format!("agentry:audit:tool-calls:{brief_id}");
    let entries: Vec<String> = redis::Commands::lrange(conn, &key, 0, -1)?;
    let mut out = Vec::with_capacity(entries.len());
    for s in entries {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
            out.push(v);
        }
    }
    Ok(out)
}

fn redis_value_as_str(v: &redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(b) => std::str::from_utf8(b).ok().map(String::from),
        redis::Value::SimpleString(s) => Some(s.clone()),
        _ => None,
    }
}

/// First→last `at` timestamp delta across the transcript's JSONL lines,
/// in whole seconds. Returns 0 for an empty transcript or one whose
/// timestamps don't parse as RFC3339.
fn wall_seconds_from_transcript(body: &str) -> u64 {
    let mut first: Option<i64> = None;
    let mut last: Option<i64> = None;
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(ts) = parse_ts(&v) else { continue };
        first.get_or_insert(ts);
        last = Some(ts);
    }
    match (first, last) {
        (Some(a), Some(b)) if b >= a => u64::try_from(b - a).unwrap_or(0),
        _ => 0,
    }
}

fn parse_ts(v: &serde_json::Value) -> Option<i64> {
    let s = v
        .get("at")
        .or_else(|| v.get("timestamp"))
        .and_then(|t| t.as_str())?;
    parse_rfc3339_secs(s)
}

/// Tiny RFC3339-to-epoch-seconds parser. Whole seconds only — chrono
/// would be overkill for a one-shot transcript scan, and trace-query's
/// dep set is constrained by spec.
fn parse_rfc3339_secs(s: &str) -> Option<i64> {
    // Accept e.g. 2026-04-30T12:34:56Z or 2026-04-30T12:34:56.123+00:00.
    if s.len() < 19 {
        return None;
    }
    let (year, month, day) = parse_date_parts(s)?;
    let (hour, minute, second) = parse_time_parts(s)?;
    Some(
        days_from_civil(year, month, day) * 86400
            + i64::from(hour) * 3600
            + i64::from(minute) * 60
            + i64::from(second),
    )
}

fn parse_date_parts(s: &str) -> Option<(i64, u32, u32)> {
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    Some((year, month, day))
}

fn parse_time_parts(s: &str) -> Option<(u32, u32, u32)> {
    let hour: u32 = s.get(11..13)?.parse().ok()?;
    let minute: u32 = s.get(14..16)?.parse().ok()?;
    let second: u32 = s.get(17..19)?.parse().ok()?;
    Some((hour, minute, second))
}

/// Howard Hinnant's days-from-civil. Returns days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = u64::try_from(y - era * 400).unwrap_or(0);
    let m = u64::from(m);
    let d = u64::from(d);
    let doy = (153 * if m > 2 { m - 3 } else { m + 9 } + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + i64::try_from(doe).unwrap_or(0) - 719468
}
