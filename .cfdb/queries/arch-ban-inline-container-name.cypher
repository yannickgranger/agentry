// arch-ban-inline-container-name.cypher — ban inline reconstruction of
// the canonical `agentry-{agent_id}` container name format outside the
// single source of truth `PodmanSpawner::container_name`.
//
// Spec source: `specs/concepts/spawner.md` § `#### Operational invariants
// (not enforced by graph-specs)`, bullet 1 (Canonical container name):
// "Every production container is named via `PodmanSpawner::container_name`
// (`crates/orchestrator-runtime/src/spawner.rs:122`). The helper is the
// single source of truth for the prefix and shape."
//
// Rationale: the canonical name shape is the only identifier
// `daemon_resume`'s `container_alive` probe uses to classify orphans on
// daemon boot, the only filter key the wall-clock reaper and operator
// abort path use to locate a brief's containers via `podman kill {name}`,
// and the only handle the watchdog uses to kill an over-budget container.
// If the prefix or shape ever changed (e.g., to add a forge
// discriminator), every consumer must observe the change atomically.
// Inline reconstruction at multiple callsites would drift silently.
//
// History: prior to #669 (closes #668), three production callsites
// (`cli_abort.rs:195`, `daemon_resume.rs:363`, `watchdog.rs:454`)
// reconstructed `format!("agentry-{agent_id}")` inline because the
// `container_name` helper was private. #669 pub-ified the helper and
// migrated the three callsites to delegate through it. This fence rule
// prevents regression.
//
// Mechanism: cfdb v0.4.0+ models `:Literal` nodes for `syn::Lit::Str`
// occurrences in production source (RFC-041). This rule matches any
// `:Literal` whose value starts with `agentry-{` (covering both the
// named-interpolation form `agentry-{agent_id}` and any hypothetical
// positional-interpolation form `agentry-{}`) in production scope,
// exempting only the canonical helper's file.
//
// Scope filter:
// - `l.value =~ 'agentry-\\{.*'` — regex matches any literal beginning
//   with `agentry-{`. Catches `agentry-{agent_id}` (the canonical form
//   the helper emits), `agentry-{}` (positional interpolation), and any
//   `agentry-{<ident>}` future variant. Does NOT match the doctrine-
//   correct prefixes that do not interpolate at the same position
//   (`agentry-net`, `agentry-pre-diff-{}-{}`, `agentry-sccache-redis`,
//   the `agentry-*-v0` topology names, etc.) because none of them have
//   `{` immediately after `agentry-`.
// - `l.is_test = false` — production-only. Migration / contract tests
//   may legitimately reference the literal as a negative assertion;
//   such tests live under `#[cfg(test)]` and are excluded.
// - `NOT l.file =~ '.*orchestrator-runtime/src/spawner(/[^/]+)?\\.rs$'` —
//   exempts the canonical helper's file. The literal at
//   `spawner.rs:122` (`format!("agentry-{agent_id}")` inside
//   `PodmanSpawner::container_name`) IS the source of truth and must
//   not be banned. Path regex anchored to the file suffix to remain
//   portable across path-normalization differences (same precedent
//   as `arch-ban-target-repo-slug-free-fn`).
//
// Why a literal-ban regex and not exact equality: defence in depth. A
// future contributor who writes `format!("agentry-{}", agent_id)`
// (positional form) would bypass an exact-equality match on
// `'agentry-{agent_id}'`. The regex form catches both the named and
// positional interpolations from a single rule.
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   None. Verified zero violations on `origin/develop` tip d8696d3
//   (post-#669 merge, 2026-05-19). The only `agentry-{...}` literal in
//   the workspace is at `spawner.rs:122`, which the file-regex exempts.
//
// Companion-trigger surface: a violation of this rule is itself the
// negative test — adding `format!("agentry-{anything}")` (any
// interpolation form starting with `agentry-{`) to any production
// file outside `spawner.rs` would emit a `:Literal` row matching the
// regex + the `is_test = false` filter + the file-not-spawner filter.
//
// Sibling fence rules queued in `spawner.md`'s Fence-rule roadmap
// (separate PRs):
// - `arch-ban-inline-brief-label.cypher` — bans
//   `format!("agentry.brief={...}")` outside `PodmanSpawner::run_agent`.
// - `arch-ban-podman-outside-spawner.cypher` — bans
//   `tokio::process::Command::new("podman")` outside the spawner
//   module's call-graph.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-inline-container-name.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value =~ 'agentry-\\{.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*orchestrator-runtime/src/spawner(/[^/]+)?\\.rs$'
RETURN l.file, l.line, l.col, l.value
