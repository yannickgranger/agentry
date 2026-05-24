// arch-ban-role-merge-not-ci-watcher.cypher — pin the Gitea merge endpoint
// to the single role authorised to call it.
//
// Surfaces every `:Literal` whose value names the Gitea PR-merge endpoint
// pattern (`.../pulls/{...}/merge`) anywhere in production code OUTSIDE
// `crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs`. That binary
// (the ci-watcher role) is the doctrine-sanctioned merger: it polls CI,
// detects success, and POSTs the merge call (see ci_watcher_runner.rs:359
// `dispatch_ci_state`). Every other path to the merge endpoint is a leak
// surface — a future role-runner or orchestrator helper that quietly opens
// a second mouth feeding the same wedge state the dashboard surfaces as
// "Failed (PR merged)".
//
// The fence catches format-string literals like
//   format!("https://{}/api/v1/repos/{}/{}/pulls/{}/merge", ...)
// and bare-string equivalents. It does NOT catch a hand-rolled split
// across multiple `concat!` arms (low-value evasion vector — reviewer
// catches it because the literal still names `/merge` somewhere).
//
// Filters:
// - `l.is_test = false` — production source only; integ tests that drive
//   the forge directly through HTTP mocks are exempt.
// - `NOT l.file =~ '.*/agentry-role-runtime/src/bin/ci_watcher_runner\\.rs$'`
//   — the one authorised caller.
//
// Pre-existing violations confirmed pre-merge (2026-05-24, fsm-merge-rail
// audit):
//   grep -rn 'pulls/.*/merge' crates/ --include='*.rs' \
//     | grep -v ci_watcher_runner | grep -v tests
//   → 0 matches
//
// Sibling rail components in this PR sequence:
// - PR B: status-publisher in daemon that POSTs `brief-fsm-shipped`
//   commit status; the merge call from ci-watcher is then gated on that
//   status being `success`.
// - PR C: branch-protection assertion at daemon boot that requires the
//   `brief-fsm-shipped` context on `develop`.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-role-merge-not-ci-watcher.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value =~ '.*pulls/\\{[^}]*\\}/merge.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*/agentry-role-runtime/src/bin/ci_watcher_runner\\.rs$'
RETURN l.value, l.crate, l.file, l.line
