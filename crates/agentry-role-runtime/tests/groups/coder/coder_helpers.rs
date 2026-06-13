//! Tests for the coder pure helpers, migrated from the inline
//! `#[cfg(test)] mod tests` block of `src/bin/coder_claude_runner.rs`
//! when the helpers were promoted to the lib (brief X.7c).

use agentry_role_runtime::bundle::{parse_brief_context, PriorFinding};
use agentry_role_runtime::git_diff::{diff_has_no_rs_files_in, working_tree_has_any_changes_in};
use agentry_role_runtime::parse_util::slice_json_object;
use agentry_role_runtime::precommit_gate::{
    body_has_verb_syntax, collect_blocker_findings, is_v1_plus_topology, parse_self_review_object,
};
use agentry_role_runtime::prompt::{
    build_coder_prompt, build_recon_prompt, build_rework_banner, build_self_review_prompt,
};
use agentry_role_runtime::trace::mech_finding_warn;
use agentry_role_runtime::SELF_REVIEW_ISSUE_BODY_BUDGET;
use orchestrator_types::Severity;
use serde_json::json;

#[test]
fn collect_blocker_findings_filters_by_severity() {
    let bundle = json!({
        "team_context": {
            "messages": [{"payload": {"findings": [
                {"severity": "blocker", "message": "x", "prohibitions": ["a"], "requirements": ["b"]},
                {"severity": "warn", "message": "y"}
            ]}}]
        }
    });
    let v = collect_blocker_findings(&bundle);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].message, "x");
    assert_eq!(v[0].prohibitions, vec!["a"]);
}

#[test]
fn build_rework_banner_joins_with_semicolons_and_keeps_dollar_brace_literal() {
    let f = vec![PriorFinding {
        message: "bad".into(),
        prohibitions: vec!["p1".into(), "p2".into()],
        requirements: vec!["r1".into()],
        ordinal: 0,
    }];
    let b = build_rework_banner(&f, None);
    assert!(b.contains("- BLOCKER: bad"));
    assert!(b.contains("Prohibitions: p1; p2"));
    assert!(b.contains("Requirements: r1"));
    assert!(b.contains("git diff ${base_branch}...HEAD"));
    // No round tag when rework_round is None.
    assert!(!b.contains("round"));
}

#[test]
fn build_rework_banner_round_tag_shows_round_and_cap() {
    let f = vec![PriorFinding {
        message: "bad".into(),
        prohibitions: vec![],
        requirements: vec![],
        ordinal: 0,
    }];
    // Round 2 of 3 (hard cap).
    let b = build_rework_banner(&f, Some(2));
    assert!(
        b.contains("round 2 of 3"),
        "banner must show 'round 2 of 3': {b}"
    );
    assert!(
        b.contains("hard cap"),
        "banner must mention 'hard cap': {b}"
    );
}

#[test]
fn build_coder_prompt_contains_required_anchors() {
    let p = build_coder_prompt("develop", "auto/brf_x", "", "Fix bug", "CREATE foo.rs:10");
    assert!(p.contains("branch \"develop\""));
    assert!(p.contains("branch \"auto/brf_x\""));
    assert!(p.contains("Task title: Fix bug"));
    assert!(p.contains("CREATE foo.rs:10"));
    // Regression fence (#1505): the coder ships no toolchain and never runs
    // cargo (INV-allowed_tools-coder-no-compile-path). The prompt MUST NOT
    // carry a `cargo`-bearing acceptance command — the verifier tier compiles.
    assert!(!p.contains("cargo"));
    assert!(p.contains("verifier tier"));
    // The coder's discovery tools are stated positively (cfdb via ra-query,
    // graph-specs) — not a mid-session validation runner (#1573).
    assert!(p.contains("ra-query"));
    // Regression fence (RFC §4 Slice E): the reverse-cascade mandate is present
    // so the coder knows to enumerate callers via ra_query_callers before writing
    // any change that alters a signature or type.
    assert!(p.contains("ra_query_callers"));
    assert!(p.contains("alters an existing signature or type"));
    assert!(p.contains("insufficient for cascade"));
    // Regression fence (#1656 informational-routing): the coder is informed that
    // a new top-level `pub` type is graph-specs-coupled to a same-PR `##` heading
    // it cannot author, and must promote a draft / keep it private / PARK rather
    // than grind to budget exhaustion on a Captain-domain gap.
    assert!(p.contains("graph-specs rail"));
    // Regression fence (#1777): the scratch-location teaching is present — the
    // fs:write permit fence kills the whole session on the first out-of-scope
    // write (three rounds of brf_work_1762 died on a /tmp scratch script,
    // invisibly, before this teaching and the faithful ScopeKilled verdict).
    assert!(p.contains("Scratch files are NO exception"));
    assert!(p.contains("NEVER /tmp"));
    assert!(p.contains("subagent's"));
    assert!(p.contains("specs/drafts/"));
    assert!(p.contains("PARK a disagreement naming the type"));
}

#[test]
fn build_coder_prompt_names_local_reuse_surface() {
    // Regression fence (#1760): B3b2 v2 incident — the coder died attempting
    // `git fetch` for a ref already present locally as origin/auto/* because
    // the prompt did not teach the workspace git surface. Verify the assembled
    // prompt (a) states prior-attempt branches are available as local
    // origin/auto/* refs, (b) prohibits network git operations, and (c)
    // prohibits settings self-modification as a refusal-class violation.
    let p = build_coder_prompt("develop", "auto/brf_1760", "", "title", "body");
    // (a) prior-attempt branches present as local origin/auto/* refs
    assert!(
        p.contains("origin/auto/"),
        "prompt must name origin/auto/* refs as the local reuse surface"
    );
    assert!(
        p.contains("prior-attempt"),
        "prompt must state that prior-attempt branches are already present locally"
    );
    assert!(
        p.contains("remote-tracking ref"),
        "prompt must identify the local refs as remote-tracking refs"
    );
    // (b) network git operations are forbidden
    assert!(
        p.contains("git fetch"),
        "prompt must name git fetch as a forbidden network operation"
    );
    assert!(
        p.contains("capability surface"),
        "prompt must frame network git as outside the coder's capability surface"
    );
    // (c) settings self-modification is a refusal-class violation
    assert!(
        p.contains("refusal-class violation"),
        "prompt must state that self-granting network access via settings is a refusal-class violation"
    );
    assert!(
        p.contains("kills the session"),
        "prompt must state that the violation kills the session"
    );
}

#[test]
fn build_coder_prompt_states_capability_surface() {
    // Regression fence (#1765): INV-agent_contract-coder-capability-from-prompt-not-settings.
    // The coder prompt MUST name the sanctioned rtk read verbs as the explicit Bash
    // inventory and MUST state that the mounted settings file is NOT the capability
    // inventory and must never be read to infer capabilities.
    let p = build_coder_prompt("develop", "auto/brf_1765", "", "title", "body");
    // Positive enumeration of the sanctioned rtk read verbs.
    assert!(
        p.contains("rtk grep"),
        "coder prompt must name rtk grep as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk git show"),
        "coder prompt must name rtk git show as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk git diff"),
        "coder prompt must name rtk git diff as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk read"),
        "coder prompt must name rtk read as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk find"),
        "coder prompt must name rtk find as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk ls"),
        "coder prompt must name rtk ls as a sanctioned Bash verb"
    );
    // Settings file is NOT the inventory; must never be read to infer tools.
    assert!(
        p.contains("NOT the capability inventory"),
        "coder prompt must state the settings file is NOT the capability inventory"
    );
    assert!(
        p.contains("must never be read to infer"),
        "coder prompt must state the settings file must never be read to infer tools"
    );
    // The invariant name is cited so the session can trace the rule.
    assert!(
        p.contains("INV-agent_contract-coder-capability-from-prompt-not-settings"),
        "coder prompt must cite the governing invariant by name"
    );
    // This prompt is the complete inventory — no need to look elsewhere.
    assert!(
        p.contains("complete inventory"),
        "coder prompt must state it is the complete inventory"
    );
}

#[test]
fn build_recon_prompt_contains_required_anchors() {
    // First-attempt: no prior findings → byte-for-byte same output as pre-rework.
    let p = build_recon_prompt(
        "develop",
        "auto/brf_x",
        "Fix bug",
        "CREATE foo.rs:10",
        &[],
        None,
        "/recon/rework_decision.json",
    );
    // Read-only + no-commit framing.
    assert!(p.contains("READ-ONLY RECON PASS"));
    assert!(p.contains("MUST NOT commit or push"));
    // The decision artifact path (the fixed const the gate/verifier read).
    assert!(p.contains("/recon/decision.json"));
    // The ReconDecision JSON shape fields, verbatim from
    // orchestrator_types::Citation.
    assert!(p.contains("\"citations\""));
    assert!(p.contains("\"claim\""));
    assert!(p.contains("\"file\""));
    assert!(p.contains("\"line_start\""));
    assert!(p.contains("\"line_end\""));
    // Gate + verifier consequences are stated.
    assert!(p.contains("BLOCKS the write pass"));
    assert!(p.contains("REJECTED"));
    // Task context threaded through (base_branch + write-pass branch +
    // title + body verb). The base_branch sits on its own wrapped line in
    // the prompt, so assert on the quoted value, not an adjacent-word phrase.
    assert!(p.contains("\"develop\""));
    assert!(p.contains("\"auto/brf_x\""));
    assert!(p.contains("Fix bug"));
    assert!(p.contains("CREATE foo.rs:10"));
    // Regression fence (RFC §4 Slice E): the reverse-cascade mandate is present
    // so the recon pass knows to enumerate callers of any signature it will change
    // before scaffolding the write pass.
    assert!(p.contains("ra_query_callers"));
    assert!(p.contains("Reverse-dependency mandate"));
    assert!(p.contains("insufficient for cascade"));
    // First-attempt invariant: rework section must NOT appear.
    assert!(
        !p.contains("REWORK CONTEXT"),
        "first-attempt recon prompt must not contain rework section"
    );
    // Regression fence (#1760): recon pass also runs in the same workspace;
    // it must be taught that prior-attempt branches are already local and
    // that network git is outside its capability surface.
    assert!(
        p.contains("origin/auto/"),
        "recon prompt must name origin/auto/* refs as the local reuse surface"
    );
    assert!(
        p.contains("prior-attempt"),
        "recon prompt must state prior-attempt branches are already present locally"
    );
    assert!(
        p.contains("capability surface"),
        "recon prompt must frame network git as outside capability surface"
    );
    assert!(
        p.contains("refusal-class violation"),
        "recon prompt must state that settings self-modification is a refusal-class violation"
    );
}

#[test]
fn build_recon_prompt_states_capability_surface() {
    // Regression fence (#1765): INV-agent_contract-coder-capability-from-prompt-not-settings.
    // The recon prompt MUST carry the same capability-surface statement as the
    // coder write-pass prompt: sanctioned rtk read verbs enumerated explicitly,
    // settings file declared NOT the inventory and never to be read.
    let p = build_recon_prompt(
        "develop",
        "auto/brf_1765",
        "title",
        "body",
        &[],
        None,
        "/recon/rework_decision.json",
    );
    // Positive enumeration of the sanctioned rtk read verbs.
    assert!(
        p.contains("rtk grep"),
        "recon prompt must name rtk grep as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk git show"),
        "recon prompt must name rtk git show as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk git diff"),
        "recon prompt must name rtk git diff as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk read"),
        "recon prompt must name rtk read as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk find"),
        "recon prompt must name rtk find as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk ls"),
        "recon prompt must name rtk ls as a sanctioned Bash verb"
    );
    // Settings file is NOT the inventory; must never be read to infer tools.
    assert!(
        p.contains("NOT the capability inventory"),
        "recon prompt must state the settings file is NOT the capability inventory"
    );
    assert!(
        p.contains("must never be read to infer"),
        "recon prompt must state the settings file must never be read to infer tools"
    );
    // The invariant name is cited so the session can trace the rule.
    assert!(
        p.contains("INV-agent_contract-coder-capability-from-prompt-not-settings"),
        "recon prompt must cite the governing invariant by name"
    );
    // This prompt is the complete inventory — no need to look elsewhere.
    assert!(
        p.contains("complete inventory"),
        "recon prompt must state it is the complete inventory"
    );
    // First-attempt invariant: rework section must NOT appear.
    assert!(
        !p.contains("REWORK CONTEXT"),
        "first-attempt recon prompt must not contain rework section"
    );
}

#[test]
fn is_v1_plus_topology_matches_v1_through_v99() {
    assert!(is_v1_plus_topology("agentry-self-host-v1"));
    assert!(is_v1_plus_topology("agentry-self-host-v2"));
    assert!(is_v1_plus_topology("agentry-self-host-v9"));
    assert!(is_v1_plus_topology("agentry-self-host-v12"));
    assert!(is_v1_plus_topology("foo-v123"));
}

#[test]
fn is_v1_plus_topology_rejects_v0_and_other_shapes() {
    assert!(!is_v1_plus_topology("agentry-self-host-v0"));
    assert!(!is_v1_plus_topology("agentry-self-host"));
    assert!(!is_v1_plus_topology(""));
    assert!(!is_v1_plus_topology("v1")); // no leading '-'
    assert!(!is_v1_plus_topology("agentry-v")); // empty digits
    assert!(!is_v1_plus_topology("agentry-vx1")); // leading non-digit before v
    assert!(!is_v1_plus_topology("agentry-v01")); // leading zero
    assert!(!is_v1_plus_topology("agentry-self-host-v1-extra")); // suffix after digits
}

#[test]
fn body_has_verb_syntax_recognises_bare_verbs() {
    assert!(body_has_verb_syntax("CREATE foo.rs:10\nUPDATE bar.rs:20"));
    assert!(body_has_verb_syntax("UPDATE foo.rs:10"));
    assert!(body_has_verb_syntax("REPLACE foo.rs:10"));
    assert!(body_has_verb_syntax("DELETE foo.rs:10"));
    assert!(body_has_verb_syntax("MOVE foo.rs:10 -> bar.rs:20"));
}

#[test]
fn body_has_verb_syntax_recognises_numbered_headings() {
    assert!(body_has_verb_syntax("### 1. CREATE foo.rs"));
    assert!(body_has_verb_syntax("### 12. UPDATE foo.rs"));
    assert!(body_has_verb_syntax("preamble\n### 3. MOVE foo.rs"));
}

#[test]
fn body_has_verb_syntax_rejects_free_form() {
    assert!(!body_has_verb_syntax("just a description"));
    assert!(!body_has_verb_syntax(""));
    assert!(!body_has_verb_syntax("create foo.rs"));
    assert!(!body_has_verb_syntax("CREATEx foo.rs"));
    assert!(!body_has_verb_syntax("### CREATE foo.rs"));
    assert!(!body_has_verb_syntax("# CREATE foo.rs"));
}

#[test]
fn slice_json_object_picks_outer_braces() {
    assert_eq!(
        slice_json_object("prefix{\"a\":1}suffix"),
        Some("{\"a\":1}")
    );
    assert_eq!(
        slice_json_object("garbage {\"x\":\"y\"}"),
        Some("{\"x\":\"y\"}")
    );
}

#[test]
fn slice_json_object_returns_none_when_missing() {
    assert_eq!(slice_json_object("no braces"), None);
    assert_eq!(slice_json_object("} only closing"), None);
    assert_eq!(slice_json_object("{ only opening"), None);
}

#[test]
fn parse_self_review_object_extracts_fields() {
    let raw = r#"```json
    {"all_applied": false, "unapplied": ["verb 1", "verb 2"]}
    ```"#;
    let r = parse_self_review_object(raw).expect("parse");
    assert!(!r.all_applied);
    assert_eq!(r.unapplied.len(), 2);
    assert_eq!(r.unapplied[0].verb, "verb 1");
    assert_eq!(r.unapplied[1].verb, "verb 2");
}

#[test]
fn parse_self_review_object_handles_structured_unapplied() {
    let raw = r#"{"all_applied": false, "unapplied": [{"verb": "CREATE foo.md uses StageA heading", "applied_form": "wrote ## SizeCatalog instead", "rationale": "graph-specs convention is CamelCase code-anchored heading, not em-dash prose"}]}"#;
    let parsed = parse_self_review_object(raw).expect("parses");
    assert_eq!(parsed.unapplied.len(), 1);
    assert_eq!(
        parsed.unapplied[0].verb,
        "CREATE foo.md uses StageA heading"
    );
    assert!(parsed.unapplied[0].rationale.contains("graph-specs"));
}

#[test]
fn parse_self_review_object_back_compat_accepts_string_array() {
    let raw = r#"{"all_applied": false, "unapplied": ["legacy string verb"]}"#;
    let parsed = parse_self_review_object(raw).expect("parses");
    assert_eq!(parsed.unapplied.len(), 1);
    assert_eq!(parsed.unapplied[0].verb, "legacy string verb");
    assert!(parsed.unapplied[0].applied_form.is_empty());
    assert!(parsed.unapplied[0].rationale.is_empty());
}

#[test]
fn parse_self_review_object_defaults_all_applied_when_absent() {
    let raw = r#"{"unapplied": []}"#;
    let r = parse_self_review_object(raw).expect("parse");
    assert!(r.all_applied);
    assert!(r.unapplied.is_empty());
}

#[test]
fn parse_self_review_object_returns_none_for_prose() {
    assert_eq!(parse_self_review_object("just prose"), None);
    assert_eq!(parse_self_review_object("} backwards {"), None);
}

#[test]
fn parse_self_review_object_returns_none_for_array() {
    assert_eq!(parse_self_review_object("[1, 2, 3]"), None);
}

#[test]
fn build_self_review_prompt_includes_diff_and_body_head() {
    let p = build_self_review_prompt("CREATE foo.rs:10", "DIFF_TEXT");
    assert!(p.contains("CREATE foo.rs:10"));
    assert!(p.contains("DIFF_TEXT"));
    assert!(p.contains("all_applied"));
    assert!(p.contains("unapplied"));
    assert!(p.contains("starting with { and ending with }"));
}

#[test]
fn build_self_review_prompt_truncates_long_body() {
    // Use a marker char that doesn't appear elsewhere in the prompt
    // template — the longest run of consecutive markers is the body
    // head, capped at SELF_REVIEW_ISSUE_BODY_BUDGET.
    let body = "Q".repeat(5000);
    let p = build_self_review_prompt(&body, "diff");
    let longest_q_run = p.split(|c: char| c != 'Q').map(str::len).max().unwrap_or(0);
    assert_eq!(longest_q_run, SELF_REVIEW_ISSUE_BODY_BUDGET);
}

#[test]
fn mech_finding_warn_uses_warn_severity() {
    let f = mech_finding_warn("ra-query", "dead-pub", "x is unused");
    assert!(matches!(f.severity, Severity::Warn));
    assert_eq!(f.category, "dead-pub");
}

#[test]
fn parse_brief_context_pulls_all_fields() {
    let bundle = json!({
        "brief": {
            "id": "brf_42",
            "topology": {"name": "agentry-self-host-v0"},
            "payload": {
                "issue_title": "T",
                "issue_body": "BODY",
                "acceptance": "cargo test",
                "base_branch": "develop"
            }
        },
        "permit": {"agent_id": "agt_xyz"},
        "team_context": {"messages": []}
    });
    let ctx = parse_brief_context(&bundle);
    assert_eq!(ctx.brief_id, "brf_42");
    assert_eq!(ctx.branch, "auto/brf_42");
    assert_eq!(ctx.topology_name, "agentry-self-host-v0");
    assert_eq!(ctx.acceptance, "cargo test");
    assert_eq!(ctx.base_branch, "develop");
    assert_eq!(ctx.issue_title, "T");
    assert_eq!(ctx.issue_body, "BODY");
    assert!(ctx.rework_banner.is_empty());
    assert!(ctx.blocker_findings.is_empty());
    assert!(ctx.allowed_tools.is_empty());
}

#[test]
fn parse_brief_context_builds_rework_banner_with_findings() {
    let bundle = json!({
        "brief": {
            "id": "brf_1",
            "topology": {"name": "agentry-self-host-v0"},
            "payload": {"issue_body": "x"}
        },
        "permit": {"agent_id": "a"},
        "team_context": {
            "messages": [{"payload": {"findings": [
                {"severity": "blocker", "message": "rework me", "prohibitions": [], "requirements": []}
            ]}}]
        }
    });
    let ctx = parse_brief_context(&bundle);
    assert!(ctx.rework_banner.contains("REWORK iteration"));
    assert!(ctx.rework_banner.contains("rework me"));
    assert_eq!(ctx.blocker_findings.len(), 1);
    // No rework_round in payload → no round tag.
    assert!(!ctx.rework_banner.contains("round"));
}

#[test]
fn parse_brief_context_rework_banner_carries_round_tag_when_present() {
    let bundle = json!({
        "brief": {
            "id": "brf_1",
            "topology": {"name": "agentry-self-host-v0"},
            "payload": {"issue_body": "x"}
        },
        "permit": {"agent_id": "a"},
        "team_context": {
            "messages": [{"payload": {
                "findings": [
                    {"severity": "blocker", "message": "fix me", "prohibitions": [], "requirements": []}
                ],
                "rework_round": 1,
                "rework_cap": 3
            }}]
        }
    });
    let ctx = parse_brief_context(&bundle);
    assert!(
        ctx.rework_banner.contains("round 1 of 3"),
        "banner must carry round tag from payload: {}",
        ctx.rework_banner
    );
}

/// When the messages array accumulates entries across rework rounds, the most-recent
/// message (last in array) must win. This pins the `iter().rev().find_map` fix:
/// forward iteration would return round 1 even on round 2 or 3.
#[test]
fn parse_brief_context_rework_banner_uses_most_recent_round_multi_message() {
    // Simulate three accumulated messages: rounds 1, 2, and 3.
    let bundle = json!({
        "brief": {
            "id": "brf_multi",
            "topology": {"name": "agentry-self-host-v0"},
            "payload": {"issue_body": "x"}
        },
        "permit": {"agent_id": "a"},
        "team_context": {
            "messages": [
                {"payload": {
                    "findings": [{"severity": "blocker", "message": "round1 err", "prohibitions": [], "requirements": []}],
                    "rework_round": 1,
                    "rework_cap": 3
                }},
                {"payload": {
                    "findings": [{"severity": "blocker", "message": "round2 err", "prohibitions": [], "requirements": []}],
                    "rework_round": 2,
                    "rework_cap": 3
                }},
                {"payload": {
                    "findings": [{"severity": "blocker", "message": "round3 err", "prohibitions": [], "requirements": []}],
                    "rework_round": 3,
                    "rework_cap": 3
                }}
            ]
        }
    });
    let ctx = parse_brief_context(&bundle);
    assert!(
        ctx.rework_banner.contains("round 3 of 3"),
        "banner must show current round 3, not stale round 1: {}",
        ctx.rework_banner
    );
}

/// Two accumulated messages (rounds 1 then 2): banner must reflect round 2.
#[test]
fn parse_brief_context_rework_banner_uses_most_recent_round_two_messages() {
    let bundle = json!({
        "brief": {
            "id": "brf_two",
            "topology": {"name": "agentry-self-host-v0"},
            "payload": {"issue_body": "x"}
        },
        "permit": {"agent_id": "a"},
        "team_context": {
            "messages": [
                {"payload": {
                    "findings": [{"severity": "blocker", "message": "old err", "prohibitions": [], "requirements": []}],
                    "rework_round": 1,
                    "rework_cap": 3
                }},
                {"payload": {
                    "findings": [{"severity": "blocker", "message": "new err", "prohibitions": [], "requirements": []}],
                    "rework_round": 2,
                    "rework_cap": 3
                }}
            ]
        }
    });
    let ctx = parse_brief_context(&bundle);
    assert!(
        ctx.rework_banner.contains("round 2 of 3"),
        "banner must show current round 2, not stale round 1: {}",
        ctx.rework_banner
    );
}

#[test]
fn parse_brief_context_pulls_allowed_tools_from_permit() {
    let bundle = json!({
        "brief": {"id": "brf_x", "topology": {"name": "agentry-self-host-v0"}, "payload": {}},
        "permit": {"agent_id": "a", "allowed_tools": ["Read", "Bash(*)"]},
        "team_context": {"messages": []}
    });
    let ctx = parse_brief_context(&bundle);
    assert_eq!(
        ctx.allowed_tools,
        vec!["Read".to_string(), "Bash(*)".to_string()]
    );
}

// ---------------------------------------------------------------------------
// diff_has_no_rs_files_in: scaffold a temp git repo with `main` + feature
// branch and a local bare clone as `origin`, so the probe can resolve
// `origin/main` and diff against it.
// ---------------------------------------------------------------------------

fn git(dir: &std::path::Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?} failed in {dir:?}: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write_file(dir: &std::path::Path, name: &str, body: &str) {
    std::fs::write(dir.join(name), body).expect("write file");
}

fn scaffold_repo_with_origin(temp: &std::path::Path) -> std::path::PathBuf {
    let work = temp.join("work");
    let bare = temp.join("bare.git");
    std::fs::create_dir_all(&work).expect("mkdir work");
    let bare_str = bare.to_str().expect("bare path utf-8");
    git(temp, &["init", "--bare", "-b", "main", bare_str]);
    git(&work, &["init", "-b", "main"]);
    git(&work, &["config", "user.email", "t@t"]);
    git(&work, &["config", "user.name", "t"]);
    git(&work, &["config", "commit.gpgsign", "false"]);
    git(&work, &["remote", "add", "origin", bare_str]);
    write_file(&work, "README.md", "init\n");
    git(&work, &["add", "README.md"]);
    git(&work, &["commit", "-m", "init"]);
    git(&work, &["push", "origin", "main"]);
    git(&work, &["checkout", "-b", "feature"]);
    work
}

#[test]
fn diff_has_no_rs_files_in_returns_true_when_only_md_changed() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    write_file(&work, "NOTES.md", "more docs\n");
    git(&work, &["add", "NOTES.md"]);
    git(&work, &["commit", "-m", "docs only"]);
    let r = diff_has_no_rs_files_in(&work, "main").expect("probe ok");
    assert!(r, "expected Ok(true) when only .md changed");
}

#[test]
fn diff_has_no_rs_files_in_returns_false_when_rs_changed() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    write_file(&work, "thing.rs", "pub fn x() {}\n");
    git(&work, &["add", "thing.rs"]);
    git(&work, &["commit", "-m", "add rs"]);
    let r = diff_has_no_rs_files_in(&work, "main").expect("probe ok");
    assert!(!r, "expected Ok(false) when a .rs file changed");
}

// The probe MUST see working-tree changes too — at coder exitpoint time
// the agent's edits are uncommitted, and the gate-skip decision depends
// on whether ANY .rs file differs from base, not just committed deltas.
// Regression guard for #628.

#[test]
fn diff_has_no_rs_files_in_returns_false_when_rs_modified_in_working_tree() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    // Working-tree edit only — NO git add, NO commit.
    write_file(&work, "thing.rs", "pub fn x() {}\n");
    let r = diff_has_no_rs_files_in(&work, "main").expect("probe ok");
    assert!(
        !r,
        "expected Ok(false) when working tree has .rs changes (uncommitted)"
    );
}

#[test]
fn diff_has_no_rs_files_in_returns_false_when_rs_staged_not_committed() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    write_file(&work, "thing.rs", "pub fn x() {}\n");
    git(&work, &["add", "thing.rs"]);
    // Staged but NOT committed.
    let r = diff_has_no_rs_files_in(&work, "main").expect("probe ok");
    assert!(!r, "expected Ok(false) when .rs is staged (uncommitted)");
}

#[test]
fn diff_has_no_rs_files_in_returns_true_when_only_md_modified_in_working_tree() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    write_file(&work, "NOTES.md", "wip docs\n");
    // No add, no commit — pure working-tree edit on .md only.
    let r = diff_has_no_rs_files_in(&work, "main").expect("probe ok");
    assert!(r, "expected Ok(true) when only .md edited in working tree");
}

// ---------------------------------------------------------------------------
// working_tree_has_any_changes_in: true no-op probe used by the coder
// exitpoint to short-circuit only when the working tree is completely
// clean — across all file extensions, not just .rs.
// ---------------------------------------------------------------------------

#[test]
fn working_tree_has_any_changes_in_returns_true_when_only_md_changed() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    write_file(&work, "NOTES.md", "doc edit\n");
    let r = working_tree_has_any_changes_in(&work).expect("probe ok");
    assert!(r, "expected Ok(true) when an .md file is modified");
}

#[test]
fn working_tree_has_any_changes_in_returns_true_when_only_cypher_changed() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    write_file(&work, "query.cypher", "MATCH (n) RETURN n\n");
    let r = working_tree_has_any_changes_in(&work).expect("probe ok");
    assert!(r, "expected Ok(true) when a .cypher file is modified");
}

#[test]
fn working_tree_has_any_changes_in_returns_false_when_clean() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    let r = working_tree_has_any_changes_in(&work).expect("probe ok");
    assert!(!r, "expected Ok(false) when working tree is clean");
}

#[test]
fn working_tree_has_any_changes_in_returns_true_when_rs_changed() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = scaffold_repo_with_origin(temp.path());
    write_file(&work, "thing.rs", "pub fn x() {}\n");
    let r = working_tree_has_any_changes_in(&work).expect("probe ok");
    assert!(r, "expected Ok(true) when a .rs file is modified");
}
