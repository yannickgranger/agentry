// arch-ban-dreaming-cluster-window-literal.cypher — ban the literal
// AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS everywhere EXCEPT the runner
// crate (legitimate env-read boundary) and the spawner file (legitimate
// injection point).
//
// Spec source: specs/concepts/configuration.md ## DreamingConfig
//   "No string literals for these env names exist in production source
//   outside the runner crate (legitimate env-read boundary) and the
//   spawner file (legitimate injection point)."
//
// Rationale: the post-mortem-clusterer runner reads this env var at its
// container boundary via std::env::var — the only correct site. The spawner
// injects it via --env so the value from cfg.dreaming.cluster_window_seconds
// reaches the runner. All other production files that reference this literal
// would indicate a split-brain regression (bypassing the typed Config and
// the spawner-injection mechanism).
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str. A
// std::env::var("AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS") call in any
// file other than the two exempted sites yields a :Literal matching the
// equality filter below and returns as a violation.
//
// Exemptions (structural, not an allowlist of metric violations):
// - agentry-role-runtime crate: the post-mortem-clusterer runner binary is
//   the legitimate env-read boundary. It reads the value injected by the
//   spawner at container startup (post_mortem_clusterer.rs:212).
// - orchestrator-runtime/src/spawner.rs: the spawner injects the env var
//   unconditionally on every container spawn via --env. The literal appears
//   inside the format! arg for the --env injection string.
//
// Scope filters: NOT an allowlist of metric violations — same shape as
// arch-ban-podman-outside-spawner.cypher. Zero violations expected after
// this slice lands.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-dreaming-cluster-window-literal.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value = 'AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS'
  AND l.is_test = false
  AND l.crate <> 'agentry-role-runtime'
  AND NOT l.file =~ '.*orchestrator-runtime/src/spawner\\.rs$'
RETURN l.value, l.crate, l.file, l.line
