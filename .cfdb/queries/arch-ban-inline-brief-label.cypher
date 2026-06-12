// arch-ban-inline-brief-label.cypher — ban inline reconstruction of the
// canonical `agentry.brief={brief_id}` container label outside the
// single write site `PodmanSpawner::run_agent` in
// `crates/orchestrator-runtime/src/spawner.rs`.
//
// Spec source: `specs/concepts/spawner.md` § `#### Operational invariants
// (not enforced by graph-specs)`, bullet 2 (Canonical container labels):
// every production container is stamped with the `agentry.brief={brief_id}`
// label at the single spawn site.
//
// Rationale: the `agentry.brief={brief_id}` label is the only structural
// anchor that survives a daemon crash before a `:state_log` entry lands.
// The wall-clock reaper filters by this label (`label=agentry.brief={id}`
// in `reaper_redis.rs:229`) to locate a brief's containers and stop them;
// the operator abort path (`bin/orchestrator.rs:193`) uses the same
// `label=agentry.brief` filter to enumerate all agentry-labelled
// containers. If the label key or shape ever changed, every consumer
// must observe the change atomically. Inline reconstruction of the
// `agentry.brief={...}` literal at multiple write sites would drift
// silently and break orphan recovery.
//
// Mechanism: cfdb v0.4.0+ models `:Literal` nodes for `syn::Lit::Str`
// occurrences in production source (RFC-041). This rule matches any
// `:Literal` whose value begins with `agentry.brief={` in production
// scope, exempting only the canonical spawn-site file.
//
// Scope filter:
// - `l.value =~ '^agentry\\.brief=\\{.*'` — regex anchored at the start
//   of the literal value, matching only literals that begin with
//   `agentry.brief={`. Catches `agentry.brief={brief.id}` (the canonical
//   form the spawn site emits), `agentry.brief={}` (positional
//   interpolation), and any `agentry.brief={<ident>}` future variant.
//   The `^` anchor intentionally excludes the consumer-side filter
//   literals `label=agentry.brief={}` at `reaper_redis.rs:229` and the
//   bare `label=agentry.brief` at `bin/orchestrator.rs:193`, both of
//   which carry the `label=` prefix and are reading the label, not
//   writing it. The dot in `agentry.brief` is regex-escaped
//   (`\\.`) so the rule does not over-match a hypothetical
//   `agentry-brief={...}` neighbour.
// - `l.is_test = false` — production-only. Migration / contract tests
//   may legitimately reference the literal as a negative assertion;
//   such tests live under `#[cfg(test)]` and are excluded.
// - `NOT l.file =~ '.*orchestrator-runtime/src/spawner(/[^/]+)?\\.rs$'` —
//   exempts the canonical spawn site. The literal at `spawner.rs:315`
//   (`format!("agentry.brief={}", brief.id)` inside
//   `PodmanSpawner::run_agent`) IS the source of truth and must not
//   be banned. Path regex anchored to the file suffix to remain
//   portable across path-normalization differences (same precedent
//   as `arch-ban-inline-container-name`).
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   None. Verified zero violations on `origin/develop` tip post-#670
//   merge: the only `agentry.brief={...}` literal in the workspace is
//   at `spawner.rs:315`, which the file-regex exempts. The `label=`-
//   prefixed consumer-side filters at `reaper_redis.rs:229` and
//   `bin/orchestrator.rs:193` are excluded by the `^` anchor.
//
// Sibling fence rules (PRs in `spawner.md`'s Fence-rule roadmap):
// - `arch-ban-inline-container-name.cypher` — landed in #670 on
//   develop; bans `format!("agentry-{...}")` outside
//   `PodmanSpawner::container_name`. Use as the prose-structure and
//   scope-filter template.
// - `arch-ban-podman-outside-spawner.cypher` — queued as #672; bans
//   `tokio::process::Command::new("podman")` outside the spawner
//   module's call-graph.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-inline-brief-label.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value =~ '^agentry\\.brief=\\{.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*orchestrator-runtime/src/spawner(/[^/]+)?\\.rs$'
RETURN l.file, l.line, l.col, l.value
