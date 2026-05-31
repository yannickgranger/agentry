// arch-ban-auto-branch-literal.cypher — ban string literals containing
// "auto/" outside the canonical constructor, confining the fleet-branch
// prefix to a single definition point (G6 drain).
//
// Spec source: specs/concepts/git_operator.md #### auto-branch namespace
//   The literal "auto/" is fenced to orchestrator_types::brief::auto_branch,
//   which is the single location of the prefix since the G6 drain. The
//   git-op layer re-exports it via coder_precommit::git_operator::auto_branch;
//   no copy of the literal is needed elsewhere.
//
// Precedent: .cfdb/queries/arch-ban-substrate-auth-key-literal.cypher
//   (PR #879 — same fence-template structure).
//
// Rationale: every fleet-produced PR branch follows the convention
// `auto/<brief_id>`. Operators reading the trace stream or the forge
// identify fleet branches by the `auto/` prefix; sweepers key off it to
// find orphan branches. An inline `format!("auto/{id}")` at any new call
// site can silently diverge from the canonical prefix — drift breaks forge
// lookups, sweeper logic, and any tool that pattern-matches on `auto/`.
// Routing all construction through orchestrator_types::brief::auto_branch
// makes the literal a single point of change, detectable by rename or
// audit.
//
// LEGITIMATE BOUNDARY (exempted by file exclusion):
//   crates/orchestrator-types/src/brief.rs — defines auto_branch(),
//   the canonical and only permitted location of the "auto/" literal.
//   coder_precommit::git_operator::auto_branch delegates to it for
//   API compatibility with the git-op binary layer; no second literal
//   copy is needed.
//
// ALLOWLISTED LITERALS (not branch-name constructors; verified zero
// additional branch-construction violations pre-merge):
//
//   1. Exact value "auto/" — used in workspace.rs strip_prefix("auto/")
//      to parse an auto-branch name back to its brief_id component.
//      This is the inverse of construction: reading the namespace, not
//      writing a branch name.
//
//   2. Exact value "refs/heads/auto/" — git for-each-ref filter used by
//      the orphan-branch sweeper to enumerate all fleet branches in a
//      bare repo. A ref-space query argument, not a branch-name
//      constructor.
//
//   3. Pattern .*auto/\*.* — log-message strings that describe the
//      auto/* branch namespace in human-readable prose (e.g.
//      "boot: orphan auto/* branch sweep complete"). The literal `*`
//      character distinguishes these from construction-form values such
//      as "auto/{brief_id}" or "auto/{}".
//
//   4. Pattern ^<span.* — HTML template strings whose "auto/" occurrence
//      is inside a title= attribute pointing the operator at a branch
//      name for manual recovery (e.g. "check for PR matching
//      auto/<brief_id> branch"). Human-readable display, not a
//      branch-name constructor.
//
// Mechanism: cfdb extracts string :Literal nodes from `syn::Lit::Str`.
// Any format string written as `format!("auto/{...}")` or bare string
// literal `"auto/..."` in source becomes a :Literal whose value matches
// the pattern below. Function calls (`auto_branch(id)`) are :CallSite
// nodes, not :Literal nodes — they are not matched by this rule.
//
// Filters:
//   l.is_test = false — production source only; test fixtures that
//   construct branches under arbitrary ids for setup/teardown are
//   exempted.
//
// Zero existing violations confirmed pre-merge (2026-05-23, G6 drain):
//   git grep -nE '"auto/\{' -- 'crates/' \
//     ':!crates/orchestrator-types/src/brief.rs' \
//     ':!*/tests/*'
//   → 0 matches

MATCH (l:Literal)
WHERE l.value =~ '.*auto/.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*/orchestrator-types/src/brief\\.rs$'
  AND NOT l.value = "auto/"
  AND NOT l.value = "refs/heads/auto/"
  AND NOT l.value =~ '.*auto/\\*.*'
  AND NOT l.value =~ '^<span.*'
RETURN l.value, l.crate, l.file, l.line
