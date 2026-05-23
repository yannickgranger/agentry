// arch-ban-work-root-env-literal.cypher — ban direct std::env::var reads of
// AGENTRY_WORK_ROOT or AGENTRY_WORKSPACE__WORK_ROOT env names outside the
// typed WorkspaceConfig.
//
// Spec source: specs/concepts/configuration.md ## WorkspaceConfig
//   "No string literals for this env name exist in production source."
//
// Rationale: AGENTRY_WORK_ROOT was previously read directly via std::env::var
// in daemon.rs (default_work_root), creating split-brain: three call sites
// (daemon.rs:handle_brief, captain.rs:cmd_ground, captain.rs:cmd_freshness)
// each re-read the env at the point of use instead of receiving a resolved
// value from Config. After centralizing into WorkspaceConfig and migrating
// the env name to the figment double-underscore convention
// (AGENTRY_WORKSPACE__WORK_ROOT), figment auto-populates from the new name —
// no literal strings remain in production source. This fence prevents
// reintroduction in EITHER form (old bare name or new double-underscore name).
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str. Each
// std::env::var("AGENTRY_WORK_ROOT") or std::env::var("AGENTRY_WORKSPACE__WORK_ROOT")
// call yields a :Literal whose value matches the pattern below. The regex
// matches both forms — figment derives the new form from struct field names so
// no literals remain after the migration.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may reference
//   these env names freely.

MATCH (l:Literal)
WHERE l.value =~ '^AGENTRY_WORK_ROOT$|^AGENTRY_WORKSPACE__WORK_ROOT$'
  AND l.is_test = false
RETURN l.value, l.crate, l.file, l.line
