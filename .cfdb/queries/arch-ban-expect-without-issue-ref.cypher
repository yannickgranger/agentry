// arch-ban-expect-without-issue-ref.cypher — ban .expect() calls whose
// rationale string does not cite a tracking issue OR a known-invariant phrase.
//
// Context: `.expect("message")` panics identically to `.unwrap()` when the
// rationale string is not tied to a tracking issue or a verifiable
// guaranteed-by-construction invariant. The arch-ban-unwrap-in-prod.cypher
// rule already bans bare `.unwrap()`; this rule closes the renamed-unwrap
// escape hatch. (Defect B of #1155.)
//
// A rationale string is ACCEPTABLE if it contains at least one of:
//   - a tracking-issue ref matching `#\d+`  (e.g. "#1155")
//   - one of the known-invariant phrases enumerated from the production
//     census in issue #1155:
//       "must compile"        — regex compilation on const-string patterns
//       "always serializable" — type-system JSON invariants
//       "mutex poisoned"      — std::sync::Mutex poison convention
//       "lock poisoned"       — std::sync::Mutex/RwLock poison convention
//       "just checked"        — preceding-statement length/is_some guard
//       "filtered to"         — preceding-statement filter guard
//       "implies"             — logical-consequence of a prior assertion
//
// Mechanism: the rule joins CallSite nodes (callee_path='expect') with
// Literal nodes at the same file+line. The l.value =~ '.* .*' filter
// restricts to multi-word prose messages (containing a space), excluding
// short single-word identifiers such as "HOME" or "git" that may appear
// on the same source line but are not the .expect() argument. Because cfdb
// does not emit a direct CallSite→argument-Literal edge (SchemaVersion
// v0.4.0), the same-line heuristic is the canonical matching strategy.
//
// Scope:
// - caller.is_test = false AND cs.is_test = false — production code only.
// - NOT cs.file =~ '.*/bin/.*'  — bin entry-points excluded (they may
//   legitimately panic on mis-configured environments and the binary
//   layer is outside the library discipline boundary).
// - NOT cs.file =~ '.*/tests/.*' — integration test paths excluded.
//
// Multi-line expect calls (`.expect(\n  "message")`): the Literal for the
// message is on a different line than the CallSite, so this rule does NOT
// cover them. All production .expect() calls that this rule targets must
// be written as single-line: `.expect("message with #issue or phrase")`.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-expect-without-issue-ref.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.
//
// INV-back-link: <none for this rule — Defect B has no specs/concepts/ binding;
//   CLAUDE.md ## Methodology fence-mandatory clause is the spec source>

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite), (l:Literal)
WHERE cs.callee_path = 'expect'
  AND caller.is_test = false
  AND cs.is_test = false
  AND NOT cs.file =~ '.*/bin/.*'
  AND NOT cs.file =~ '.*/tests/.*'
  AND cs.file = l.file
  AND cs.line = l.line
  AND l.value =~ '.* .*'
  AND NOT l.value =~ '.*(must compile|always serializable|mutex poisoned|lock poisoned|just checked|filtered to|implies|#[0-9]+).*'
RETURN caller.qname, caller.crate, cs.file, cs.line, l.value
