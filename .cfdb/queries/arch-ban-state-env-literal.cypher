// arch-ban-state-env-literal.cypher — ban direct std::env::var reads of
// AGENTRY_STATE_* env names (both old single-underscore and new double-underscore
// forms) outside the typed StateConfig.
//
// Spec source: specs/concepts/configuration.md ## StateConfig
//   "No string literals for this env name exist in production source."
//
// Rationale: AGENTRY_STATE_PATH was previously read directly via std::env::var
// at two sites with identical default-fallback logic (daemon.rs and
// orchestrator.rs), creating split-brain: the same default
// (~/.config/agentry/state.db) was duplicated across two binaries, both
// bypassing typed Config. After centralizing into StateConfig and migrating
// the env name to the double-underscore figment convention
// (AGENTRY_STATE__PATH), figment auto-populates from the new name — no literal
// strings remain in production source. This fence prevents reintroduction in
// EITHER form (old single-underscore or new double-underscore).
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str. Each
// std::env::var("AGENTRY_STATE_*") call yields a :Literal whose value matches
// the pattern below. The regex matches both the old single-underscore form
// (AGENTRY_STATE_PATH) and the new double-underscore form
// (AGENTRY_STATE__PATH) — figment derives the new form from struct field names
// so no literals remain after the migration.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may reference
//   these env names freely.

MATCH (l:Literal)
WHERE l.value =~ '^AGENTRY_STATE_.*'
  AND l.is_test = false
RETURN l.value, l.crate, l.file, l.line
