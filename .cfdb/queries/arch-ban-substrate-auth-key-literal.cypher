// arch-ban-substrate-auth-key-literal.cypher — ban string literals
// matching the substrate-auth Redis-key namespace outside the
// auth_probe module's legitimate boundary.
//
// Spec source: specs/concepts/intake_validation.md ## ProbeRunner
//   (the Substrate-auth probe behavior extension was extracted to the
//   ProbeRunner H2 during the 2026-05-23 concept-extraction drain — PR
//   #876 — and the trait surface was signature-gated by graph-specs in
//   PR #878.)
//
// Rationale: substrate-auth Redis keys are owned by
// `orchestrator_runtime::auth_probe`. The canonical constants
// (`KEY_AUTH_PROBE_AT`, `KEY_AUTH_DOWN`, `KEY_AUTH_PROBE_FAILURES`)
// exist precisely so callers reference the typed const, not the raw
// string. Re-introducing the literal anywhere else bypasses the typed
// constants, creates a split-brain (rename the const without updating
// the literal site → silent divergence on the next refresh), and
// erodes the substrate-auth contract that PR #876 + #878 just
// canonicalized.
//
// LEGITIMATE BOUNDARIES (exempted below):
//   crates/orchestrator-runtime/src/auth_probe.rs (canonical owner —
//   defines the three KEY_AUTH_* constants and the ProbeRunner trait
//   that uses them)
//
// Mechanism: cfdb extracts string :Literal nodes from `syn::Lit::Str`.
// Any RESP / Redis command argument literally written as
// `"agentry:substrate:..."` in source becomes a :Literal whose value
// matches the pattern below. Constants referenced by NAME (e.g.
// `KEY_AUTH_PROBE_AT`) are :Item nodes, not :Literal nodes — they are
// not matched by this rule.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may
//   construct probe state under arbitrary keys for setup/teardown.
//
// Zero existing violations confirmed pre-merge:
//   git grep -nE '"agentry:substrate:[a-z_]+' -- 'crates/' \
//     ':!crates/orchestrator-runtime/src/auth_probe.rs' \
//     ':!*/tests/*'
//   → 0 matches (verified 2026-05-23 on develop tip 7a18e0c).

MATCH (l:Literal)
WHERE l.value =~ '^agentry:substrate:.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*/orchestrator-runtime/src/auth_probe.rs$'
RETURN l.value, l.crate, l.file, l.line
