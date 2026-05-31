//! Unit tests for the dispatch-time verb-freshness probe (issue #1256).
//!
//! These pin the pure parsing and classification helpers without driving
//! a forge mock. The HTTP-fronted wrapper around `classify_verb_against_state`
//! is exercised at acceptance time when an operator runs `captain dispatch`
//! against a live brief.

use orchestrator_runtime::captain_freshness::{
    classify_verb_against_state, parse_verbs, probe_result_to_outcome, salient_token, StaleVerb,
    Verb, VerbFileState, VerbFreshnessOutcome, VerbKind,
};

#[test]
fn parse_verbs_handles_bare_create_with_line() {
    let body = "CREATE crates/foo/src/bar.rs:1 — add helper fn";
    let verbs = parse_verbs(body);
    assert_eq!(verbs.len(), 1, "expected one verb, got {verbs:?}");
    let v = &verbs[0];
    assert_eq!(v.kind, VerbKind::Create);
    assert_eq!(v.path, "crates/foo/src/bar.rs");
    assert_eq!(v.line, Some(1));
    assert!(v.description.contains("add helper fn"));
    assert_eq!(v.dst, None);
}

#[test]
fn parse_verbs_recognises_numbered_heading_prefix() {
    let body = "### 12. UPDATE crates/x/src/y.rs:20 tighten the FooBar contract";
    let verbs = parse_verbs(body);
    assert_eq!(verbs.len(), 1);
    assert_eq!(verbs[0].kind, VerbKind::Update);
    assert_eq!(verbs[0].path, "crates/x/src/y.rs");
    assert_eq!(verbs[0].line, Some(20));
}

#[test]
fn parse_verbs_extracts_move_src_and_dst() {
    let body = "MOVE crates/old/path.rs -> crates/new/path.rs";
    let verbs = parse_verbs(body);
    assert_eq!(verbs.len(), 1);
    assert_eq!(verbs[0].kind, VerbKind::Move);
    assert_eq!(verbs[0].path, "crates/old/path.rs");
    assert_eq!(verbs[0].dst.as_deref(), Some("crates/new/path.rs"));
}

#[test]
fn parse_verbs_skips_lowercase_and_non_verb_lines() {
    let body = "create foo.rs\nUPDATE\n# heading\njust prose\nUPDATE crates/a.rs:1 something";
    let verbs = parse_verbs(body);
    assert_eq!(verbs.len(), 1, "got {verbs:?}");
    assert_eq!(verbs[0].path, "crates/a.rs");
}

#[test]
fn salient_token_picks_longest_alphanumeric_run() {
    let s = "add the long_identifier_name helper for foo";
    assert_eq!(salient_token(s), Some("long_identifier_name".to_string()));
}

#[test]
fn salient_token_returns_none_when_no_token_at_least_12_chars() {
    let s = "tiny one two";
    assert_eq!(salient_token(s), None);
}

#[test]
fn salient_token_accepts_colon_colon_qname() {
    let s = "wire up captain_freshness::detect_stale_verbs";
    assert_eq!(
        salient_token(s),
        Some("captain_freshness::detect_stale_verbs".to_string())
    );
}

#[test]
fn classify_create_pre_applied_when_file_present() {
    let v = Verb {
        kind: VerbKind::Create,
        path: "crates/foo/new.rs".into(),
        line: None,
        dst: None,
        description: String::new(),
        raw: "CREATE crates/foo/new.rs".into(),
    };
    let state = VerbFileState::Present("anything".into());
    let stale = classify_verb_against_state(&v, &state, None);
    let s = stale.expect("expected stale verdict, got fresh");
    assert!(s.reason.contains("file already exists"), "{}", s.reason);
}

#[test]
fn classify_create_fresh_when_file_absent() {
    let v = Verb {
        kind: VerbKind::Create,
        path: "crates/foo/new.rs".into(),
        line: None,
        dst: None,
        description: String::new(),
        raw: "CREATE crates/foo/new.rs".into(),
    };
    let stale = classify_verb_against_state(&v, &VerbFileState::Absent, None);
    assert!(stale.is_none(), "expected fresh verdict, got {stale:?}");
}

#[test]
fn classify_delete_pre_applied_when_file_absent() {
    let v = Verb {
        kind: VerbKind::Delete,
        path: "crates/foo/gone.rs".into(),
        line: None,
        dst: None,
        description: String::new(),
        raw: "DELETE crates/foo/gone.rs".into(),
    };
    let stale = classify_verb_against_state(&v, &VerbFileState::Absent, None);
    let s = stale.expect("expected stale verdict");
    assert!(s.reason.contains("file absent"), "{}", s.reason);
}

#[test]
fn classify_update_pre_applied_when_description_substring_present() {
    let v = Verb {
        kind: VerbKind::Update,
        path: "crates/foo/src/freshness.rs".into(),
        line: None,
        dst: None,
        description: "add detect_stale_verbs helper".into(),
        raw: "UPDATE crates/foo/src/freshness.rs add detect_stale_verbs helper".into(),
    };
    let state = VerbFileState::Present(
        "pub fn detect_stale_verbs(_x: &[u8]) -> Vec<()> { Vec::new() }\n".into(),
    );
    let stale = classify_verb_against_state(&v, &state, None);
    let s = stale.expect("expected stale verdict");
    assert!(s.reason.contains("description substring"), "{}", s.reason);
}

#[test]
fn classify_update_fresh_when_description_substring_absent() {
    let v = Verb {
        kind: VerbKind::Update,
        path: "crates/foo/src/freshness.rs".into(),
        line: None,
        dst: None,
        description: "add detect_stale_verbs helper".into(),
        raw: "UPDATE crates/foo/src/freshness.rs add detect_stale_verbs helper".into(),
    };
    let state = VerbFileState::Present("nothing related here\n".into());
    let stale = classify_verb_against_state(&v, &state, None);
    assert!(stale.is_none(), "expected fresh, got {stale:?}");
}

#[test]
fn classify_update_fresh_when_no_salient_token() {
    let v = Verb {
        kind: VerbKind::Update,
        path: "crates/foo/src/x.rs".into(),
        line: None,
        dst: None,
        description: "fix it".into(),
        raw: "UPDATE crates/foo/src/x.rs fix it".into(),
    };
    let state = VerbFileState::Present("fix it is in this file but we are conservative".into());
    let stale = classify_verb_against_state(&v, &state, None);
    assert!(
        stale.is_none(),
        "expected conservative fresh verdict, got {stale:?}"
    );
}

// --- #1427: insert-after-existing-anchor verbs must not false-positive ---
//
// The canonical failing verb (from the refused relocation brief):
//   UPDATE .../lib.rs: add `pub mod brief_sequencer;` immediately after the
//   existing `pub mod brief_execution_driver;` line
// The verb ADDS `brief_sequencer` (absent) and only NAMES the anchor
// `brief_execution_driver` to position it. The old longest-salient-token
// heuristic picked the longer anchor and declared the verb pre-applied.

#[test]
fn classify_update_fresh_when_added_symbol_absent_despite_anchor_present() {
    // AC #1: not flagged when the introduced symbol is absent, even though the
    // positional anchor is present at HEAD.
    let v = Verb {
        kind: VerbKind::Update,
        path: "crates/orchestrator-runtime/src/lib.rs".into(),
        line: None,
        dst: None,
        description: "add `pub mod brief_sequencer;` immediately after the existing \
                      `pub mod brief_execution_driver;` line"
            .into(),
        raw: "UPDATE crates/orchestrator-runtime/src/lib.rs: add `pub mod brief_sequencer;` \
              immediately after the existing `pub mod brief_execution_driver;` line"
            .into(),
    };
    // HEAD has the anchor module but NOT the one being added.
    let state = VerbFileState::Present("pub mod brief_execution_driver;\npub mod daemon;\n".into());
    let stale = classify_verb_against_state(&v, &state, None);
    assert!(
        stale.is_none(),
        "anchor reference must not count as pre-applied (#1427), got {stale:?}"
    );
}

#[test]
fn classify_update_pre_applied_when_added_symbol_present() {
    // AC #2: a genuinely pre-applied add-verb IS still flagged — the introduced
    // symbol itself is already present at HEAD.
    let v = Verb {
        kind: VerbKind::Update,
        path: "crates/orchestrator-runtime/src/lib.rs".into(),
        line: None,
        dst: None,
        description: "add `pub mod brief_sequencer;` immediately after the existing \
                      `pub mod brief_execution_driver;` line"
            .into(),
        raw: "UPDATE crates/orchestrator-runtime/src/lib.rs: add `pub mod brief_sequencer;` \
              immediately after the existing `pub mod brief_execution_driver;` line"
            .into(),
    };
    let state = VerbFileState::Present(
        "pub mod brief_execution_driver;\npub mod brief_sequencer;\npub mod daemon;\n".into(),
    );
    let stale = classify_verb_against_state(&v, &state, None);
    let s = stale.expect("added symbol present at HEAD must flag stale");
    assert!(
        s.reason.contains("brief_sequencer"),
        "reason must name the introduced symbol, not the anchor: {}",
        s.reason
    );
}

#[test]
fn classify_update_fresh_anchor_only_without_backticks() {
    // The anchor-clause exclusion also holds when the description carries no
    // backtick span: the introduced symbol precedes the positional marker.
    let v = Verb {
        kind: VerbKind::Update,
        path: "crates/foo/src/registry.rs".into(),
        line: None,
        dst: None,
        description: "add register_new_handler after the existing dispatch_legacy_handler".into(),
        raw: "UPDATE crates/foo/src/registry.rs add register_new_handler after the existing \
              dispatch_legacy_handler"
            .into(),
    };
    // HEAD has only the anchor.
    let state = VerbFileState::Present("fn dispatch_legacy_handler() {}\n".into());
    let stale = classify_verb_against_state(&v, &state, None);
    assert!(
        stale.is_none(),
        "anchor after a positional marker must not count (#1427), got {stale:?}"
    );
}

#[test]
fn classify_move_pre_applied_when_src_absent_and_dst_present() {
    let v = Verb {
        kind: VerbKind::Move,
        path: "crates/old/path.rs".into(),
        line: None,
        dst: Some("crates/new/path.rs".into()),
        description: String::new(),
        raw: "MOVE crates/old/path.rs -> crates/new/path.rs".into(),
    };
    let dst_state = VerbFileState::Present("relocated content".into());
    let stale = classify_verb_against_state(&v, &VerbFileState::Absent, Some(&dst_state));
    let s = stale.expect("expected stale verdict");
    assert!(s.reason.contains("move already applied"), "{}", s.reason);
}

#[test]
fn classify_move_fresh_when_src_present() {
    let v = Verb {
        kind: VerbKind::Move,
        path: "crates/old/path.rs".into(),
        line: None,
        dst: Some("crates/new/path.rs".into()),
        description: String::new(),
        raw: "MOVE crates/old/path.rs -> crates/new/path.rs".into(),
    };
    let stale = classify_verb_against_state(
        &v,
        &VerbFileState::Present("still here".into()),
        Some(&VerbFileState::Present("also here".into())),
    );
    assert!(stale.is_none(), "expected fresh verdict, got {stale:?}");
}

#[test]
fn stale_verb_carries_raw_line() {
    let s = StaleVerb {
        raw: "CREATE crates/x.rs".into(),
        reason: "file already exists at HEAD".into(),
    };
    assert_eq!(s.raw, "CREATE crates/x.rs");
    assert_eq!(s.reason, "file already exists at HEAD");
}

#[test]
fn parse_verbs_skips_free_form_body() {
    let body = "Just a description of an issue. No verbs here.";
    let verbs = parse_verbs(body);
    assert!(verbs.is_empty(), "got {verbs:?}");
}

#[test]
fn parse_verbs_recognises_replace_token() {
    let body = "REPLACE crates/foo/src/legacy.rs:42 swap legacy_helper for fresh_helper";
    let verbs = parse_verbs(body);
    assert_eq!(verbs.len(), 1, "got {verbs:?}");
    let v = &verbs[0];
    assert_eq!(v.kind, VerbKind::Replace);
    assert_eq!(v.path, "crates/foo/src/legacy.rs");
    assert_eq!(v.line, Some(42));
    assert!(
        v.description
            .contains("swap legacy_helper for fresh_helper"),
        "{}",
        v.description
    );
}

#[test]
fn classify_replace_pre_applied_when_description_substring_present() {
    let v = Verb {
        kind: VerbKind::Replace,
        path: "crates/foo/src/legacy.rs".into(),
        line: None,
        dst: None,
        description: "swap legacy_helper_function for fresh_helper".into(),
        raw: "REPLACE crates/foo/src/legacy.rs swap legacy_helper_function for fresh_helper".into(),
    };
    let state = VerbFileState::Present(
        "pub fn legacy_helper_function(_x: u32) -> () { /* still here */ }\n".into(),
    );
    let stale = classify_verb_against_state(&v, &state, None);
    let s = stale.expect("expected stale verdict for REPLACE; got fresh");
    assert!(s.reason.contains("description substring"), "{}", s.reason);
}

#[test]
fn classify_replace_fresh_when_description_substring_absent() {
    let v = Verb {
        kind: VerbKind::Replace,
        path: "crates/foo/src/legacy.rs".into(),
        line: None,
        dst: None,
        description: "swap legacy_helper_function for fresh_helper".into(),
        raw: "REPLACE crates/foo/src/legacy.rs swap legacy_helper_function for fresh_helper".into(),
    };
    let state = VerbFileState::Present("nothing to see here\n".into());
    let stale = classify_verb_against_state(&v, &state, None);
    assert!(
        stale.is_none(),
        "expected fresh REPLACE verdict; got {stale:?}"
    );
}

#[test]
fn probe_result_to_outcome_maps_ok_to_probed() {
    let stale = vec![StaleVerb {
        raw: "CREATE crates/x.rs".into(),
        reason: "file already exists at HEAD".into(),
    }];
    let outcome = probe_result_to_outcome(Ok(stale.clone()));
    match outcome {
        VerbFreshnessOutcome::Probed(got) => assert_eq!(got, stale),
        VerbFreshnessOutcome::Skipped(r) => panic!("expected Probed, got Skipped({r:?})"),
    }
}

#[test]
fn probe_result_to_outcome_maps_transport_error_to_skipped_fail_open() {
    let err = anyhow::anyhow!("gitea contents fetch failed: 503 Service Unavailable");
    let outcome = probe_result_to_outcome(Err(err));
    match outcome {
        VerbFreshnessOutcome::Skipped(reason) => {
            assert!(
                reason.contains("transport error") && reason.contains("fail-open"),
                "expected reason to flag transport-error fail-open; got {reason:?}"
            );
            assert!(
                reason.contains("503"),
                "expected reason to surface the underlying error context; got {reason:?}"
            );
        }
        VerbFreshnessOutcome::Probed(stale) => {
            panic!(
                "expected Skipped on transport error to preserve fail-open; got Probed({stale:?})"
            );
        }
    }
}

#[test]
fn probe_result_to_outcome_maps_network_timeout_to_skipped() {
    let err = anyhow::anyhow!("connect timeout").context("GET https://forge/contents/x.rs");
    let outcome = probe_result_to_outcome(Err(err));
    match outcome {
        VerbFreshnessOutcome::Skipped(reason) => {
            assert!(reason.contains("transport error"), "{reason:?}");
            assert!(reason.contains("timeout"), "{reason:?}");
        }
        VerbFreshnessOutcome::Probed(_) => panic!("expected Skipped on network timeout"),
    }
}
