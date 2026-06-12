//! HTML rendering helpers for the dashboard views — list/badge/chart
//! fragment renderers and the shared page shell. Relocated from
//! `views.rs` (#1949 V1); data assembly stays in `briefs_data.rs`,
//! handlers in `views.rs`.

use serde_json::Value;

use super::briefs_data::{
    count_work_brief_verdicts, RecentBriefRow, ShippedRateSeries, SHIPPED_RATE_WINDOW,
};

/// Render the disagreements block for a parked brief — one row per
/// `DisagreementSummary` plus a one-line resolution hint pointing at
/// the `captain decide` CLI. Coder-supplied strings are html-escaped
/// because they're free-text input from upstream and the rest of the
/// row is unstyled markup.
fn render_disagreements(brief_id: &str, items: &[Value]) -> String {
    let mut rows = String::new();
    for item in items {
        let verb = item.get("verb").and_then(Value::as_str).unwrap_or("");
        let applied_form = item
            .get("applied_form")
            .and_then(Value::as_str)
            .unwrap_or("");
        let rationale = item.get("rationale").and_then(Value::as_str).unwrap_or("");
        rows.push_str(&format!(
            r#"<tr class="align-top">
  <td class="px-2 py-1 font-mono text-xs text-slate-200">{verb}</td>
  <td class="px-2 py-1 font-mono text-xs text-slate-400">{applied}</td>
  <td class="px-2 py-1 text-xs text-slate-300">{rationale}</td>
</tr>"#,
            verb = html_escape(verb),
            applied = html_escape(applied_form),
            rationale = html_escape(rationale),
        ));
    }
    let id_safe = html_escape(brief_id);
    format!(
        r#"<div class="mt-2 ml-4 p-3 rounded bg-slate-900 border border-slate-800">
  <table class="w-full text-left">
    <thead><tr class="text-slate-500 text-xs uppercase tracking-wider">
      <th class="px-2 py-1">verb</th>
      <th class="px-2 py-1">applied form</th>
      <th class="px-2 py-1">rationale</th>
    </tr></thead>
    <tbody>{rows}</tbody>
  </table>
  <p class="mt-2 text-xs text-slate-400">Resolve via one of three decide verbs:</p>
  <ul class="mt-1 ml-2 text-xs list-none">
    <li class="text-slate-400 mt-1"><code class="font-mono text-slate-200">captain decide accept {id_safe}</code> — ship the coder's applied form, proceed through the post-coder chain</li>
    <li class="text-slate-400 mt-1"><code class="font-mono text-slate-200">captain decide rework {id_safe} --directive '...'</code> — re-run the coder with corrective guidance (budget-neutral, does not consume retry budget)</li>
    <li class="text-slate-400 mt-1"><code class="font-mono text-slate-200">captain decide reject {id_safe} --reason '...'</code> — TERMINAL: transitions to Failed{{CaptainRejectedDisagreement}}, converged work is orphaned</li>
  </ul>
</div>"#
    )
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Render the "Briefs in flight" `<li>` list. Falls back to a single
/// "No briefs in flight." placeholder when empty.
pub(super) fn render_active_items(active: &[Value], badges: &[String]) -> String {
    let mut out = String::new();
    for (b, badge) in active.iter().zip(badges.iter()) {
        let brief_id = b.get("id").and_then(Value::as_str).unwrap_or("?");
        let topology = b
            .get("topology")
            .and_then(|t| t.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("?");
        let at = b.get("submitted_at").and_then(Value::as_str).unwrap_or("");
        let kind = b
            .get("_dashboard_state")
            .and_then(Value::as_str)
            .unwrap_or("");
        // Post-#495b: the OperatorDecision sub-state of `Walking` is
        // surfaced via the presence of `_dashboard_disagreements`
        // rather than a distinguished `kind` string. The amber badge
        // fires off that signal directly so a topology rename of the
        // captain-decide node can't desync this affordance.
        let disagreements_value = b.get("_dashboard_disagreements").and_then(Value::as_array);
        let state_badge = render_active_state_badge(kind, disagreements_value.is_some());
        let disagreements_section = disagreements_value
            .map(|items| render_disagreements(brief_id, items))
            .unwrap_or_default();

        let issue_num = b
            .get("payload")
            .and_then(|p| p.get("issue_number"))
            .and_then(Value::as_u64)
            .filter(|&n| n != 0);
        let issue_title = b
            .get("payload")
            .and_then(|p| p.get("issue_title"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let issue_blurb = build_issue_blurb(issue_num, issue_title);

        out.push_str(&format!(
            r#"<li class="py-1 border-b border-slate-800 last:border-0">
  <a class="text-indigo-300 hover:text-indigo-200 font-mono text-sm" href="/brief/{brief_id}">{brief_id}</a>
  <span class="text-slate-400 text-xs mx-2">{topology}</span>
  <span class="text-slate-500 text-xs">{at}</span>
  {state_badge}
  {badge}
  {issue_blurb}
  {disagreements_section}
</li>"#
        ));
    }
    if out.is_empty() {
        out.push_str(r#"<li class="text-slate-500 italic text-sm">No briefs in flight.</li>"#);
    }
    out
}

/// Render a compact "what" blurb — `#<n> <title>` — for the Briefs in
/// flight list. Returns an empty string when neither field is available.
fn build_issue_blurb(issue_num: Option<u64>, title: &str) -> String {
    let title_safe = html_escape(title);
    match (issue_num, title.is_empty()) {
        (Some(n), false) => format!(
            r#"<span class="ml-2 text-slate-400 text-xs"><span class="text-slate-500">#{n}</span> {title_safe}</span>"#
        ),
        (Some(n), true) => format!(r#"<span class="ml-2 text-slate-500 text-xs">#{n}</span>"#),
        (None, false) => {
            format!(r#"<span class="ml-2 text-slate-400 text-xs">{title_safe}</span>"#)
        }
        (None, true) => String::new(),
    }
}

/// Pick the state-badge variant for an active brief — red "ORPHANED"
/// wedge, amber "AWAITING CAPTAIN DECISION" when disagreements are
/// surfaced, neutral slate badge otherwise. Empty kind → no badge.
fn render_active_state_badge(kind: &str, has_disagreements: bool) -> String {
    if kind == "orphaned" {
        // Brief 592 wedge surface: a body whose `:state` key is
        // wiped or missing. Render a distinct red badge with a
        // tooltip pointing the operator at the `auto/<id>` branch
        // so they can recover any work that may have landed
        // externally without an FSM update (cfdb#379 v3 /
        // agentry#588 v2 pattern).
        return r#"<span class="ml-2 px-2 py-0.5 rounded text-xs font-semibold bg-rose-700 text-rose-50" title="FSM state wiped; check for PR matching auto/&lt;brief_id&gt; branch — may have landed externally (agentry#594)">⚠ ORPHANED</span>"#
            .to_string();
    }
    if kind == "recon" {
        // #1968 recon surface: the brief is in the FSM-suppressed recon pass,
        // so it has a `:body` but no `:state`. It is healthy and in-flight —
        // NOT an orphan wedge. Render a distinct neutral/indigo badge so the
        // operator reads it as "recon in progress", not "lost work".
        return r#"<span class="ml-2 px-2 py-0.5 rounded text-xs font-semibold bg-indigo-700 text-indigo-50" title="recon pass in progress — FSM-suppressed read-only boot (#1968); not orphaned">⟳ RECON</span>"#
            .to_string();
    }
    if has_disagreements {
        return r#"<span class="ml-2 px-2 py-0.5 rounded text-xs font-semibold bg-amber-300 text-amber-950">⚠ AWAITING CAPTAIN DECISION</span>"#
            .to_string();
    }
    if kind.is_empty() {
        return String::new();
    }
    format!(
        r#"<span class="ml-2 px-2 py-0.5 rounded text-xs bg-slate-800 text-slate-300">{kind}</span>"#
    )
}

/// Render the "History" `<li>` list. Falls back to a single "No briefs
/// yet." placeholder when empty.
pub(super) fn render_recent_items(recent: &[RecentBriefRow]) -> String {
    let mut out = String::new();
    for row in recent {
        out.push_str(&render_recent_item(row));
    }
    if out.is_empty() {
        out.push_str(r#"<li class="text-slate-500 italic text-sm">No briefs yet.</li>"#);
    }
    out
}

/// Render a single `<li>` for the recent-briefs history list.
///
/// Bookkeeping briefs (`brf_idx_*`, synthesised by the orchestrator) are
/// rendered with a muted "bookkeeping" badge and reduced opacity so they
/// are visually distinct from work briefs at a glance, suppressing the
/// operator-misread where a shipped companion looks like work shipped.
fn render_recent_item(row: &RecentBriefRow) -> String {
    if row.bookkeeping {
        let RecentBriefRow { brief_id, at, .. } = row;
        let at_short = format_at_short(at);
        return format!(
            r#"<li class="py-1 border-b border-slate-800 last:border-0 opacity-50">
  <a class="text-slate-400 hover:text-slate-300 font-mono text-sm" href="/brief/{brief_id}">{brief_id}</a>
  <span class="mx-2 px-2 py-0.5 rounded text-xs bg-slate-900 text-slate-500">bookkeeping</span>
  <span class="text-slate-600 text-xs">{at_short}</span>
</li>"#
        );
    }
    let (badge, label): (&str, &str) = if row.kind == "failed" && row.pr_landed {
        // Brief 592: "FSM Failed but PR landed" — less alarming
        // orange-yellow tone since the work did ship even though
        // the lifecycle treated it as a failure.
        ("bg-amber-700 text-amber-50", "Failed (PR merged)")
    } else if row.kind == "shipped" {
        ("bg-emerald-900 text-emerald-200", row.kind.as_str())
    } else if row.kind == "failed" {
        ("bg-rose-900 text-rose-200", row.kind.as_str())
    } else if row.kind == "submitted" {
        ("bg-slate-800 text-slate-300", row.kind.as_str())
    } else {
        // Walking: kind is the current node's role name.
        ("bg-indigo-900 text-indigo-200", row.kind.as_str())
    };
    let RecentBriefRow {
        brief_id,
        at,
        reason,
        ..
    } = row;
    let at_short = format_at_short(at);
    let reason_span = match reason {
        Some(r) => format!(r#"<span class="text-slate-500 text-xs ml-2">{r}</span>"#),
        None => String::new(),
    };
    format!(
        r#"<li class="py-1 border-b border-slate-800 last:border-0">
  <a class="text-indigo-300 hover:text-indigo-200 font-mono text-sm" href="/brief/{brief_id}">{brief_id}</a>
  <span class="mx-2 px-2 py-0.5 rounded text-xs {badge}">{label}</span>{reason_span}
  <span class="text-slate-500 text-xs">{at_short}</span>
</li>"#
    )
}

/// Trim sub-second and timezone suffixes off an RFC3339 timestamp and
/// swap the `T` separator for a space. Returns a borrowed Cow when the
/// input has no `.` (no allocation in that path).
fn format_at_short(at: &str) -> std::borrow::Cow<'_, str> {
    at.split_once('.')
        .map(|(head, _)| head)
        .map(|s| {
            std::borrow::Cow::Owned(
                s.trim_end_matches('Z')
                    .trim_end_matches("+00:00")
                    .replacen('T', " ", 1),
            )
        })
        .unwrap_or(std::borrow::Cow::Borrowed(at))
}

/// Render the "N shown — X shipped, Y failed, ..." subtitle above the
/// recent-briefs list. Empty input → empty string.
///
/// Bookkeeping briefs (`brf_idx_*`) are counted in `n` (they appear in
/// the list) but are excluded from the shipped/failed/walking/submitted
/// breakdown — their terminal verdict reflects orchestrator bookkeeping,
/// not work outcomes, so including them skews the operator's read.
pub(super) fn render_recent_counts(recent: &[RecentBriefRow]) -> String {
    if recent.is_empty() {
        return String::new();
    }
    let n = recent.len();
    let pairs: Vec<(bool, &str)> = recent
        .iter()
        .map(|r| (r.bookkeeping, r.kind.as_str()))
        .collect();
    let (shipped, failed, walking, submitted) = count_work_brief_verdicts(&pairs);
    format!(
        r#"<div class="text-slate-500 text-xs mb-1">{n} shown — {shipped} shipped, {failed} failed, {walking} walking, {submitted} submitted</div>"#
    )
}

/// Render the shipped-rate trend chart as server-rendered HTML with an inline SVG bar chart.
///
/// Each bar represents one terminal work brief (chronological left→right):
/// - bar height = rolling rate at that point (% of chart height)
/// - bar color: emerald if the brief shipped, rose if failed
/// - dashed horizontal line marks the 50% target
///
/// Alongside the chart: current rolling figure and cumulative all-time figure.
pub(super) fn render_shipped_rate_chart(series_opt: Option<&ShippedRateSeries>) -> String {
    let Some((points, rolling_pct, cumulative_pct)) = series_opt else {
        return r#"<p class="text-slate-500 text-xs italic">No terminal work briefs yet.</p>"#
            .to_string();
    };

    let n = points.len();
    let bar_w: u32 = 8;
    let chart_h: u32 = 56;
    let svg_w = n as u32 * bar_w + 2;
    let guide_y = chart_h / 2;
    let line_x2 = svg_w.saturating_sub(1);
    let bw = bar_w - 1;
    let window = SHIPPED_RATE_WINDOW;

    let mut bars = String::new();
    for (i, &(shipped, rolling)) in points.iter().enumerate() {
        let x = i as u32 * bar_w + 1;
        let bar_h = ((rolling / 100.0) * chart_h as f64).round() as u32;
        let bar_h = bar_h.clamp(1, chart_h);
        let y = chart_h - bar_h;
        let (fill, stroke) = if shipped {
            ("#064e3b", "#10b981")
        } else {
            ("#4c0519", "#f43f5e")
        };
        bars.push_str(&format!(
            r#"<rect x="{x}" y="{y}" width="{bw}" height="{bar_h}" fill="{fill}" stroke="{stroke}" stroke-width="0.5"/>"#
        ));
    }

    let rolling_display = rolling_pct.round() as u32;
    let cumulative_display = cumulative_pct.round() as u32;
    let (rate_class, target_label) = if *rolling_pct >= 50.0 {
        ("text-emerald-400", ">= 50% target")
    } else {
        ("text-rose-400", "below 50% target")
    };
    let guide_line = format!(
        "<line x1=\"1\" y1=\"{guide_y}\" x2=\"{line_x2}\" y2=\"{guide_y}\" \
         stroke=\"#475569\" stroke-width=\"0.5\" stroke-dasharray=\"2,2\"/>"
    );

    format!(
        r#"<div class="flex items-start gap-6">
  <div class="overflow-x-auto shrink-0">
    <svg width="{svg_w}" height="{chart_h}" xmlns="http://www.w3.org/2000/svg">
      {bars}
      {guide_line}
    </svg>
  </div>
  <div class="text-xs space-y-1 min-w-max">
    <div>rolling last {window}: <span class="font-mono {rate_class}">{rolling_display}%</span> <span class="text-slate-500">[{target_label}]</span></div>
    <div class="text-slate-400">cumulative: <span class="font-mono">{cumulative_display}%</span> all-time</div>
    <div class="text-slate-600">{n} terminal work briefs</div>
  </div>
</div>"#
    )
}

// ---------- shell page ----------

pub(super) fn page(title: &str, body_html: &str) -> String {
    page_with_head_extras(title, "", body_html)
}

/// `page` variant that splices `head_extras` into the document `<head>`
/// AFTER the standard meta tags and tailwind script. Created for brief
/// 592's scoped 15s auto-refresh on the index page; the global `page`
/// helper is deliberately untouched so trace views, captain-decide
/// forms, and other routes do NOT auto-refresh and interrupt operator
/// input. Pass an empty string to opt out (the default `page` does).
pub(super) fn page_with_head_extras(title: &str, head_extras: &str, body_html: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en" class="dark">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <script src="https://cdn.tailwindcss.com"></script>
  {head_extras}
</head>
<body class="bg-slate-950 text-slate-200 font-sans min-h-screen">
  <header class="max-w-5xl mx-auto p-6 border-b border-slate-800 flex items-center gap-6">
    <a href="/" class="text-xl font-semibold text-slate-100">agentry</a>
    <nav class="flex gap-4 text-sm text-slate-400">
      <a href="/" class="hover:text-slate-200">briefs</a>
      <a href="/roles" class="hover:text-slate-200">roles</a>
      <a href="/teams" class="hover:text-slate-200">teams</a>
      <a href="/projects" class="hover:text-slate-200">projects</a>
    </nav>
    <span class="ml-auto text-slate-500 text-xs">M2</span>
  </header>
  <main class="max-w-5xl mx-auto p-6">
    {body_html}
  </main>
</body>
</html>"#
    )
}
