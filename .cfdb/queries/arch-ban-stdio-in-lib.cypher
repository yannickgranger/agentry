// arch-ban-stdio-in-lib.cypher — ban eprintln! in orchestrator-runtime
// library code (`src/`), excluding `bin/` and `cli_*.rs`.
//
// Rationale: diagnostic notes belong in structured tracing events so
// brief postmortems can reconstruct WHY a probe verdict was emitted.
// `eprintln!` is unstructured, not joinable to a brief trace stream,
// and not piped into `orchestratord.log`. The 6 `println!` rows in
// `captain_freshness.rs` (operator-facing tab-separated table) are
// allowed by the H1 prose of `specs/concepts/captain_freshness.md`
// L12-14 and are not fenced here.
//
// Allowlist: `bin/` files (CLI entry points print to stdout/stderr
// by design) and `cli_*.rs` shims (which delegate to the bin).
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (cs:CallSite)
WHERE cs.callee_path = 'eprintln'
  AND cs.file =~ '.*/orchestrator-runtime/src/.*\\.rs$'
  AND NOT cs.file =~ '.*/bin/.*\\.rs$'
  AND NOT cs.file =~ '.*/cli_.*\\.rs$'
RETURN cs.file, cs.line, cs.callee_path
