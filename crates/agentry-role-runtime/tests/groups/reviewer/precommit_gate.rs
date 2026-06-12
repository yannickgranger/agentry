//! Unit tests for the pre-commit callers gate (Phase 2.3 of #87).

use agentry_role_runtime::precommit_gate::orphan_pub_item_finding;
use agentry_role_runtime::precommit_gate::{
    decide_gate, derive_fqn, is_orphan_pub_item, parse_new_pub_items, GateDecision, NewPubItem,
};
use orchestrator_types::{FindingOrigin, Severity};

fn item(file: &str, line: u32, kind: &str, name: &str) -> NewPubItem {
    NewPubItem {
        kind: kind.to_string(),
        bare_name: name.to_string(),
        fqn: derive_fqn(file, name),
        file: file.to_string(),
        line,
    }
}

// ---------- is_orphan_pub_item ----------

#[test]
fn is_orphan_pub_item_zero_callers_is_orphan() {
    assert!(is_orphan_pub_item(0));
}

#[test]
fn is_orphan_pub_item_with_callers_is_not_orphan() {
    assert!(!is_orphan_pub_item(1));
    assert!(!is_orphan_pub_item(42));
}

#[test]
fn orphan_pub_item_finding_carries_blocker_and_anchors() {
    let it = item("crates/foo/src/lib.rs", 12, "fn", "bar");
    let f = orphan_pub_item_finding(&it);
    assert!(matches!(f.severity, Severity::Blocker));
    assert_eq!(f.category, "orphan_pub_item");
    match &f.origin {
        FindingOrigin::Mechanical { tool, rule } => {
            assert_eq!(tool, "pre_commit_callers_gate");
            assert_eq!(rule.as_deref(), Some("orphan_pub_item"));
        }
        _ => panic!("expected mechanical origin"),
    }
    assert_eq!(f.file.as_deref(), Some("crates/foo/src/lib.rs"));
    assert_eq!(f.line, Some(12));
    assert!(f.message.contains("foo::bar"));
    assert!(f.message.contains("crates/foo/src/lib.rs:12"));
    assert!(f.message.contains("zero in-repo callers"));
    assert!(f.message.contains("pub(crate)"));
}

// ---------- decide_gate (skip-on-missing-binary path + decision shape) ----------

#[test]
fn decide_gate_skips_when_ra_query_unavailable() {
    let items = vec![item("crates/foo/src/lib.rs", 1, "fn", "bar")];
    let decision = decide_gate(false, &items, |_| {
        panic!("resolver must not be called when ra-query is unavailable")
    });
    assert!(matches!(decision, GateDecision::SkippedNoRaQuery));
}

#[test]
fn decide_gate_skips_on_resolver_error() {
    let items = vec![item("crates/foo/src/lib.rs", 1, "fn", "bar")];
    let decision = decide_gate(true, &items, |_| Err("ra-query exit 1".into()));
    match decision {
        GateDecision::SkippedResolverFailed(detail) => {
            assert!(detail.contains("ra-query exit 1"));
        }
        other => panic!("expected SkippedResolverFailed, got {other:?}"),
    }
}

#[test]
fn decide_gate_clean_when_all_have_callers() {
    let items = vec![
        item("crates/foo/src/lib.rs", 1, "fn", "bar"),
        item("crates/foo/src/lib.rs", 5, "struct", "Baz"),
    ];
    let decision = decide_gate(true, &items, |_| Ok(3));
    assert!(matches!(decision, GateDecision::Clean));
}

#[test]
fn decide_gate_fires_blockers_for_orphans() {
    let items = vec![
        item("crates/foo/src/lib.rs", 1, "fn", "orphan_one"),
        item("crates/foo/src/lib.rs", 5, "struct", "OrphanTwo"),
        item("crates/foo/src/lib.rs", 9, "fn", "has_caller"),
    ];
    let decision = decide_gate(true, &items, |item| {
        if item.bare_name == "has_caller" {
            Ok(2)
        } else {
            Ok(0)
        }
    });
    match decision {
        GateDecision::BlockersFired(findings) => {
            assert_eq!(findings.len(), 2);
            assert!(findings[0].message.contains("foo::orphan_one"));
            assert!(findings[1].message.contains("foo::OrphanTwo"));
        }
        other => panic!("expected BlockersFired, got {other:?}"),
    }
}

#[test]
fn decide_gate_clean_when_no_items() {
    let decision = decide_gate(true, &[], |_| Ok(0));
    assert!(matches!(decision, GateDecision::Clean));
}

// ---------- parse_new_pub_items / derive_fqn (parser surface for the gate) ----------

#[test]
fn parse_new_pub_items_recognises_mod_and_use() {
    let diff = "\
--- a/crates/foo/src/lib.rs
+++ b/crates/foo/src/lib.rs
@@ -0,0 +1,4 @@
+pub mod inner;
+pub use crate::inner::Thing;
+pub use crate::other::Bar as Baz;
+pub fn quack() {}
";
    let items = parse_new_pub_items(diff);
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].kind, "mod");
    assert_eq!(items[0].bare_name, "inner");
    assert_eq!(items[1].kind, "use");
    assert_eq!(items[1].bare_name, "Thing");
    assert_eq!(items[2].kind, "use");
    assert_eq!(items[2].bare_name, "Baz");
    assert_eq!(items[3].kind, "fn");
    assert_eq!(items[3].bare_name, "quack");
}

#[test]
fn parse_new_pub_items_skips_pub_crate_and_pub_super() {
    let diff = "\
--- a/crates/foo/src/lib.rs
+++ b/crates/foo/src/lib.rs
@@ -0,0 +1,3 @@
+pub(crate) fn hidden() {}
+pub(super) struct AlsoHidden;
+pub fn visible() {}
";
    let items = parse_new_pub_items(diff);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].bare_name, "visible");
}

#[test]
fn derive_fqn_uses_crate_dir_with_underscores() {
    assert_eq!(
        derive_fqn("crates/agentry-role-runtime/src/lib.rs", "DoneGuard"),
        "agentry_role_runtime::DoneGuard"
    );
    assert_eq!(
        derive_fqn("crates/orchestrator-types/src/event.rs", "Brief"),
        "orchestrator_types::Brief"
    );
}

#[test]
fn derive_fqn_falls_back_to_bare_name_outside_crates() {
    assert_eq!(derive_fqn("scripts/foo.rs", "bar"), "bar");
    assert_eq!(derive_fqn("Cargo.toml", "x"), "x");
}

// ---------- regression #1630: errored callers query must not fire blockers ----------

#[test]
fn decide_gate_resolver_failure_does_not_fire_blockers() {
    // Regression for #1630: an errored callers query (e.g. ra-query receiving a
    // bare name instead of file:line:col and returning "Invalid location format")
    // must produce SkippedResolverFailed, NOT BlockersFired. A failed query is
    // not evidence of zero callers — degrade open per
    // INV-precommit_callers_gate-degrade-skipped-not-blocked.
    let items = vec![item("crates/foo/src/lib.rs", 1, "fn", "bar")];
    let decision = decide_gate(true, &items, |_| {
        Err("ra-query exit 1: Invalid location format".into())
    });
    assert!(
        !matches!(decision, GateDecision::BlockersFired(_)),
        "a failed callers query must not produce BlockersFired findings"
    );
    assert!(
        matches!(decision, GateDecision::SkippedResolverFailed(_)),
        "a failed callers query must produce SkippedResolverFailed"
    );
}

#[test]
fn parse_new_pub_items_skips_relocations() {
    // The same pub declaration deleted from one file and added in another
    // is a MOVE, not a new pub item — the gate must not treat it as
    // dead-on-arrival (the brf_work_1906 Portage scar).
    let diff = "\
--- a/crates/foo/src/old_home.rs
+++ b/crates/foo/src/old_home.rs
@@ -1,2 +1,1 @@
-pub struct Placeholder;
 pub fn stays() {}
--- a/crates/foo/src/new_home.rs
+++ b/crates/foo/src/new_home.rs
@@ -0,0 +1,2 @@
+pub struct Placeholder;
+pub fn genuinely_new() {}
";
    let items = parse_new_pub_items(diff);
    assert_eq!(
        items.len(),
        1,
        "only the genuinely new item survives: {items:?}"
    );
    assert_eq!(items[0].bare_name, "genuinely_new");
}
