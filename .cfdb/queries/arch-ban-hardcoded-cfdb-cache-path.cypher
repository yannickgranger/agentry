// arch-ban-hardcoded-cfdb-cache-path.cypher — ban hardcoded absolute cfdb
// cache-root literals outside the single config-driven source.
//
// Spec source: specs/concepts/repo_materialization.md
//   #### Operational invariants — "One config-driven cache root; never an
//   absolute compile-time literal."
//
// Rationale: `/var/lib/agentry/cfdb` (the resolver READER root) and
// `/tmp/agentry-cfdb-db-local` (the from_env fallback) were compile-time path
// literals. The reader root diverged from the work_root-derived WRITER root,
// so the intake refresh wrote a directory the resolver never read (F2);
// neither could be relocated per deployment or per executor node without a
// source edit (F8). With MaterializationConfig landed, both writer and reader
// derive from one config-driven `cache_root` (Config) and these literals are
// eliminated. This fence prevents regression.
//
// Scope: production source only (is_test = false). Does NOT match
// `/tmp/agentry-work` (daemon.rs default_work_root_inner final fallback —
// the correct config-precedence pattern, not a violation).
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str
// (RFC-041). A `/var/lib/agentry/cfdb/{slug}` format string yields a :Literal
// whose value starts with `/var/lib/agentry/cfdb`. The anchored regex below
// matches any value starting with `/var/lib/agentry/cfdb` (the `.*` covers the
// `/<slug>` suffix) OR exactly `/tmp/agentry-cfdb-db-local`.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may name these
//   paths freely (the materialization_config scaffold test asserts against
//   them).

MATCH (l:Literal)
WHERE l.value =~ '^(/var/lib/agentry/cfdb.*|/tmp/agentry-cfdb-db-local)$'
  AND l.is_test = false
RETURN l.value, l.crate, l.file, l.line
