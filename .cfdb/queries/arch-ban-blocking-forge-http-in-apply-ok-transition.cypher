// arch-ban-blocking-forge-http-in-apply-ok-transition.cypher — ban direct
// (non-detached) calls to `publish_fsm_status` from the FSM hot-path
// functions `apply_ok_transition` and `apply_err_transition`.
//
// Spec source: specs/concepts/fsm_merge_rail.md #### publish_fsm_status —
// hot-path detachment paragraph. The rail is eventually-consistent
// observability; the FSM driver MUST NOT block on forge HTTP availability.
// Both apply_ok_transition and apply_err_transition spawn publish_fsm_status
// via tokio::spawn (fire-and-forget) so the FSM driver returns immediately
// regardless of forge latency (up to FORGE_HTTP_TIMEOUT_SECONDS = 5 per
// call).
//
// Mechanism: a direct `:CallSite { callee_path = '...publish_fsm_status' }`
// joined to the caller via `[:INVOKES_AT]`. After the detach refactor, both
// publish_fsm_status call sites live INSIDE a `tokio::spawn(async move { })`
// closure. cfdb attributes closure-internal calls to the closure's anonymous
// Item, NOT to the enclosing named function — so the rule fires zero
// violations against the refactored code. A regression that moves either
// call back outside the spawn (inline await) restores the
// apply_ok_transition / apply_err_transition → publish_fsm_status direct
// INVOKES_AT edge and triggers a violation.
//
// Callee path: exact match against the fully-qualified path
// `orchestrator_runtime::fsm_merge_status::publish_fsm_status`.
// Caller qnames: exact match against the two hot-path function qnames.
// Loosening either match (partial path, prefix) risks catching test
// references or unrelated callers — false positives.
//
// Pre-existing violations (confirmed at refactor landing, issue #1083):
//   After the tokio::spawn detach, cfdb attributes both publish_fsm_status
//   calls to anonymous closure items. Direct INVOKES_AT edges from the
//   named apply_* functions to publish_fsm_status are absent.
//   Expected: 0 violations on a clean post-refactor tree.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-blocking-forge-http-in-apply-ok-transition.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path = 'orchestrator_runtime::fsm_merge_status::publish_fsm_status'
  AND caller.is_test = false
  AND cs.is_test = false
  AND caller.qname IN [
    'orchestrator_runtime::lifecycle_driver::apply_ok_transition',
    'orchestrator_runtime::lifecycle_driver::apply_err_transition'
  ]
RETURN caller.qname, cs.callee_path, cs.file, cs.line
