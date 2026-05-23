// arch-ban-workspace-root-env-literal.cypher — ban direct std::env::var reads of
// AGENTRY_WORKSPACE_ROOT (old single-underscore) or AGENTRY_WORKSPACE__WORKSPACE_ROOT
// (new figment double-underscore form) outside the typed WorkspaceConfig.
//
// Spec source: specs/concepts/configuration.md ## WorkspaceConfig
//   "No string literals for these env names exist in production source."
//
// Rationale: AGENTRY_WORKSPACE_ROOT was previously read directly via std::env::var
// in workspace.rs (BriefWorkspace::root), bypassing the typed Config and creating
// split-brain. After Slice F2, the daemon initializes WORKSPACE_ROOT at boot from
// cfg.workspace.workspace_root via BriefWorkspace::init; BriefWorkspace::root()
// reads from the RwLock static rather than the environment. Tests use
// BriefWorkspace::init/reset_for_test instead of env injection. This fence prevents
// reintroduction of EITHER the old single-underscore form or the new
// double-underscore form as env::var literal strings in production source.
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str. Each
// std::env::var("AGENTRY_WORKSPACE_ROOT") or std::env::var("AGENTRY_WORKSPACE__WORKSPACE_ROOT")
// call yields a :Literal whose value matches the pattern below. Figment derives
// the new double-underscore form from the struct field path (workspace.workspace_root)
// so no literals remain in production source after the migration.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may reference
//   these env names freely (though after F2 they no longer do so either).

MATCH (l:Literal)
WHERE l.value =~ '^AGENTRY_WORKSPACE_ROOT$|^AGENTRY_WORKSPACE__WORKSPACE_ROOT$'
  AND l.is_test = false
RETURN l.value, l.crate, l.file, l.line
