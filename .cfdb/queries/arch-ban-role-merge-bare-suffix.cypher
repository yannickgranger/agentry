// arch-ban-role-merge-bare-suffix.cypher — sibling fence to
// `arch-ban-role-merge-not-ci-watcher.cypher`. Closes the URL-string-
// splitting evasion vector documented in issue #1052.
//
// The original `arch-ban-role-merge-not-ci-watcher` rule matches the
// composed format-string pattern `.../pulls/{...}/merge.*` — catching
//
//     format!("https://{}/api/v1/repos/{}/{}/pulls/{}/merge", ...)
//
// in a single literal. It misses the obvious bypass where the caller
// splits the URL across two or more literals or via intermediate
// String::push_str chains:
//
//     let base = format!("https://{}/api/v1/repos/{}/{}/pulls/{}", ...);
//     let url = format!("{base}/merge");
//
// The second literal `"/merge"` (or `"{base}/merge"`) carries no
// `pulls/{` context and slips past the parent rule. This complementary
// rule surfaces any production literal in `agentry-role-runtime/src/bin/`
// (where the merge call MUST live in `ci_watcher_runner.rs` per
// `specs/concepts/fsm_merge_rail.md`) whose value contains the bare
// `/merge` substring. The narrow file-path filter avoids false positives
// on unrelated `/merge` URLs elsewhere in the workspace (none exist
// today; the filter keeps that property robust as the role-runner
// surface grows).
//
// Filters:
// - `l.is_test = false` — production source only.
// - `l.file =~ '.*/agentry-role-runtime/src/bin/.*\\.rs$'` — the
//   doctrine-sanctioned home for role binaries. `git merge-base` and
//   `parse_unmerged_files` references in this directory are function
//   IDs / git subcommand names, not literals containing `/merge`;
//   verified pre-merge with
//     grep -rn '/merge' crates/agentry-role-runtime/src/bin/ \
//         --include='*.rs' | grep -v ci_watcher_runner
//   → 0 matches.
// - `NOT l.file =~ '.*/ci_watcher_runner\\.rs$'` — the one authorised
//   caller of the merge endpoint (sibling to the parent rule).
//
// Pre-existing violations confirmed pre-merge (2026-05-26, issue
// #1052 drain): 0.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-role-merge-bare-suffix.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value =~ '.*/merge.*'
  AND l.is_test = false
  AND l.file =~ '.*/agentry-role-runtime/src/bin/.*\\.rs$'
  AND NOT l.file =~ '.*/ci_watcher_runner\\.rs$'
RETURN l.value, l.crate, l.file, l.line
