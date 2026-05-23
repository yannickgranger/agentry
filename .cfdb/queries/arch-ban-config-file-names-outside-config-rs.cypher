// arch-ban-config-file-names-outside-config-rs.cypher — ban
// `redis.password` and `signing.key` file-name literals outside the
// canonical config loader. These two file names denote the on-disk
// fallback paths under `~/.config/agentry/`; reading them from anywhere
// else split-brains the figment-native loader in
// `orchestrator-infra/src/config.rs::Config::load`.
//
// Spec source: specs/concepts/configuration.md (H1 prose: Config is the
// single source of truth; loaded once at binary startup).
//
// Rationale: a prior `populate_env_from_disk` helper in
// `orchestrator-runtime/src/captain_dispatch_env.rs` duplicated the disk
// read for these two files plus the AGENTRY_REDIS_PASSWORD env-bridge
// ceremony (122 lines). It has been deleted; `Config::load` now owns
// the disk fallback. This fence prevents that helper from being
// re-introduced under a different name.
//
// Operator-facing diagnostic strings that mention the directory but are
// not file-read literals (e.g. daemon.rs:185 hints at
// `~/.config/agentry/api-keys.env`) are NOT matched by this regex —
// the pattern requires the literal to END with the canonical file name.
//
// Filters:
// - l.is_test = false: production source only
// - Patterns: literal ends with `/redis.password` or `/signing.key`,
//   OR is exactly `redis.password` / `signing.key` (PathBuf join arg)

MATCH (l:Literal)
WHERE (l.value = 'redis.password'
    OR l.value = 'signing.key'
    OR l.value =~ '.*/redis\\.password$'
    OR l.value =~ '.*/signing\\.key$')
  AND l.is_test = false
  AND NOT l.file =~ '.*/orchestrator-infra/src/config.rs$'
RETURN l.value, l.crate, l.file, l.line
