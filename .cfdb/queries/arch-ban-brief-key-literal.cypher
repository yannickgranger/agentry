// arch-ban-brief-key-literal.cypher — ban string literals containing
// "agentry:brief" outside the canonical accessor surface, confining the
// per-brief key namespace to a single definition point (#1787 drain).
//
// Spec source: specs/concepts/brief_state_stream.md, the "Brief-key
//   accessors" paragraphs — the agentry:brief:{id}:* namespace resolves
//   through the accessor surface on orchestrator_types::brief::BriefId
//   (construction AND parsing); the submit stream name has a single
//   canonical constant in the redis adapter crate.
//
// Precedent: .cfdb/queries/arch-ban-auto-branch-literal.cypher
//   (same fence-template structure: single-definition-point namespace).
//
// Rationale: before #1787 the agentry:brief:{id}:{suffix} keys were
// hand-formatted at 80 src sites across 5 crates. Any new inline
// format!("agentry:brief:{id}:state") can silently diverge from the
// canonical shape — drift breaks the reaper's scans, the projector's
// writes, the dashboard's reads, and every tool that pattern-matches the
// namespace. Slices a-e routed every construction and parse through the
// BriefId accessor surface; this rule makes the drain permanent.
//
// LEGITIMATE BOUNDARY (exempted by file exclusion):
//   crates/orchestrator-types/src/brief.rs — the accessor surface: the
//   canonical and only permitted location of the "agentry:brief" key
//   literals (per-suffix accessors, sibling scan pattern, prefix parse).
//
// ALLOWLISTED LITERALS (not per-brief key constructors; verified zero
// additional violations pre-merge):
//
//   1. Exact value "agentry:briefs" — the submit STREAM name (a
//      different concept from the per-brief key namespace: the intake
//      stream all briefs ride, not a per-brief key). Its single
//      canonical constant is STREAM_BRIEFS in
//      crates/orchestrator-infra/src/redis_io.rs; the exemption is
//      file-scoped to that definition, so a future duplicate stream
//      constant elsewhere (the pre-#1787e split brain) is a violation.
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str.
// Any format string or bare literal containing "agentry:brief" in
// source becomes a :Literal matching the pattern below. Accessor calls
// are :CallSite nodes, not :Literal nodes — not matched.
//
// Filters:
//   l.is_test = false — production source only; test fixtures that
//   build keys for assertion setup are exempted.
//
// Zero existing violations confirmed pre-merge (post-#1787e):
//   git grep -nE '"agentry:brief' -- 'crates/*/src/**' \
//     ':!crates/orchestrator-types/src/brief.rs'
//   → only the single canonical "agentry:briefs" stream-constant
//     definition remains.

MATCH (l:Literal)
WHERE l.value =~ '.*agentry:brief.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*/orchestrator-types/src/brief\\.rs$'
  AND NOT (l.value = "agentry:briefs" AND l.file =~ '.*/orchestrator-infra/src/redis_io\\.rs$')
RETURN l.value, l.crate, l.file, l.line
