// arch-ban-hardcoded-cfdb-cache-path.cypher — ban hardcoded absolute cfdb
// cache-root literals outside the single config-driven source.
//
// DRAFT — council artifact. Does NOT land here. It moves to
// `.cfdb/queries/` in the S1 implementation PR, which first fixes the two
// pre-existing violations so the rule lands at zero violations (project
// rule: every new `.cypher` ships with zero existing violations).
//
// Spec source: specs/concepts/repo_materialization.md
//   #### Operational invariants — "One config-driven cache root; never an
//   absolute compile-time literal."
//
// Rationale: `/var/lib/agentry/cfdb` (anchor_resolver.rs:37, the resolver
// READER root) and `/tmp/agentry-cfdb-db-local` (intake_validation.rs:263,
// the from_env fallback) are compile-time path literals. The reader root
// diverges from the work_root-derived WRITER root, so the intake refresh
// writes a directory the resolver never reads (F2); neither can be
// relocated per deployment or per executor node without a source edit
// (F8). After MaterializationConfig lands, the root is read from Config;
// these literals are eliminated. This fence prevents regression.
//
// Scope: production source only (is_test = false). Does NOT match
// `/tmp/agentry-work` (daemon.rs default_work_root_inner final fallback —
// the correct config-precedence pattern, not a violation).
//
// Mechanism: cfdb v0.4.0+ extracts string :Literal nodes from syn::Lit::Str
// (RFC-041). The `/var/lib/agentry/cfdb/{slug}` format string at
// anchor_resolver.rs:37 yields a :Literal whose value starts with
// `/var/lib/agentry/cfdb`.
//
// Pre-landing fix list (must reach zero before this rule lands, in S1):
//   - anchor_resolver.rs:37        — /var/lib/agentry/cfdb/{slug}
//   - intake_validation.rs:263     — /tmp/agentry-cfdb-db-local

MATCH (l:Literal)
WHERE (l.value STARTS WITH '/var/lib/agentry/cfdb'
    OR l.value = '/tmp/agentry-cfdb-db-local')
  AND l.is_test = false
RETURN l.file, l.line, l.col, l.value
