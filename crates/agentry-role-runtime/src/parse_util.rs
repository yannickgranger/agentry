//! Byte-and-string slicing utilities used by reviewer / coder / auditor for
//! JSON envelope extraction and log-tail trimming. Pure functions, zero IO,
//! zero domain coupling.
//!
//! NOTE: S1b will narrow these to `pub(crate)` once consumer imports are
//! rewritten (per `.audits/agentry-role-runtime/03-rfc.md` ## D1 module map
//! row `src/parse_util.rs` — declared `pub(crate)` target, kept `pub` through
//! S1a to preserve re-export discipline).

/// Last `n` lines of `buf` joined with `\n`. UTF-8 lossy.
pub fn tail_lines(buf: &[u8], n: usize) -> String {
    let s = String::from_utf8_lossy(buf);
    let lines: Vec<&str> = s.lines().collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

/// Last `n` bytes of `buf` as a lossy UTF-8 string.
pub fn tail_bytes(buf: &[u8], n: usize) -> String {
    let start = buf.len().saturating_sub(n);
    String::from_utf8_lossy(&buf[start..]).into_owned()
}

/// Head of `s` clamped to `n` bytes, snapped down to the nearest UTF-8
/// char boundary so multi-byte chars don't get split.
pub fn head_bytes(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let mut cut = n;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s[..cut].to_string()
}

/// Strip ` ``` ` and ` ```json ` fence lines (and blank lines) from `raw`,
/// preserving everything else. Used for parsing claude replies that wrap
/// JSON in markdown code fences.
pub fn strip_fences(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for line in raw.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed == "```" || trimmed == "```json" {
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        out.push_str(trimmed);
        out.push('\n');
    }
    out
}

/// Slice the substring between the first `[` and last `]` in `text`, or
/// `None` if either is missing or `]` precedes `[`.
pub fn slice_json_array(text: &str) -> Option<&str> {
    let start = text.find('[')?;
    let end = text.rfind(']')?;
    if end < start {
        return None;
    }
    Some(&text[start..=end])
}

/// Find the last LINE-ANCHORED JSON array in text (a `[` that begins a line,
/// plus its matching `]`). Used by parse_findings as a fallback when the
/// first-pass naive slice (`slice_json_array`) captures prose containing
/// literal `[]` brackets before the actual JSON findings.
pub fn slice_last_json_array(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut start: Option<usize> = None;
    for i in (0..bytes.len()).rev() {
        if bytes[i] == b'[' && (i == 0 || bytes[i - 1] == b'\n') {
            start = Some(i);
            break;
        }
    }
    let s = start?;
    let mut depth: i32 = 0;
    for (j, &b) in bytes[s..].iter().enumerate() {
        if b == b'[' {
            depth += 1;
        } else if b == b']' {
            depth -= 1;
            if depth == 0 {
                return Some(&text[s..s + j + 1]);
            }
        }
    }
    None
}

/// Slice the substring between the first `{` and last `}` in `text`, or
/// `None` if either is missing or `}` precedes `{`.
pub fn slice_json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end < start {
        return None;
    }
    Some(&text[start..=end])
}
