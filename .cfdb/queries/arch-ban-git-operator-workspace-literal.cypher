// arch-ban-git-operator-workspace-literal.cypher — ban string literals
// containing "GIT_OPERATOR_WORKSPACE" everywhere except inside
// coder_precommit::git_operator::workspace_path, which is the sole
// legitimate reader of this env var.
//
// Spec source: specs/concepts/git_operator.md #### Workspace path contract
//   (PR #884): "The literal GIT_OPERATOR_WORKSPACE is fenced to
//   workspace_path to prevent the env contract spreading to unrelated
//   call sites."
//
// Rationale: GIT_OPERATOR_WORKSPACE is the spawner→container contract
// for the git-operator family's workspace path. It is resolved once, by
// coder_precommit::git_operator::workspace_path (defaulting to
// /workspace, requiring a .git worktree). Any other call site reading
// the env var directly splits the contract: rename or remove the var in
// the spawner and only some sites notice; the others silently fall back
// to /workspace or panic. Routing all access through workspace_path()
// keeps the contract single-point-of-injection.
//
// NOTE: this env var is distinct from the AGENTRY_* configuration
// bucket (owned by configuration.md) — the spec explicitly calls out
// the distinction. This fence is therefore also distinct from
// arch-ban-agentry-env-outside-config.cypher.
//
// LEGITIMATE BOUNDARIES (exempted below):
//   crates/coder-precommit/src/git_operator.rs — defines workspace_path(),
//   the canonical and only permitted reader of GIT_OPERATOR_WORKSPACE.
//
// TEST ALLOWLIST: test code that needs to set the env var for fixture
// setup is permitted (l.is_test = true nodes are excluded by the filter
// below — cfdb marks all items inside #[cfg(test)] or tests/ with
// is_test = true).
//
// Mechanism: cfdb extracts string :Literal nodes from `syn::Lit::Str`.
// Any source file that writes the byte sequence "GIT_OPERATOR_WORKSPACE"
// as a string literal produces a :Literal node matched by this rule.
// References via a named constant are :Item nodes and are not matched.
//
// Filters:
//   l.is_test = false — production source only; test fixtures that set
//     or assert the env var for setup/teardown are exempted.
//
// Zero existing violations confirmed pre-merge:
//   git grep -nF 'GIT_OPERATOR_WORKSPACE' -- 'crates/' \
//     ':!crates/coder-precommit/src/git_operator.rs' \
//     ':!*/tests/*'
//   → 0 matches (verified 2026-05-23 on develop tip).

MATCH (l:Literal)
WHERE l.value = "GIT_OPERATOR_WORKSPACE"
  AND l.is_test = false
  AND NOT l.file =~ '.*/coder-precommit/src/git_operator\\.rs$'
RETURN l.value, l.crate, l.file, l.line
