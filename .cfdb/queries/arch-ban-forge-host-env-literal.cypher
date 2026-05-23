// arch-ban-forge-host-env-literal.cypher — ban direct std::env::var reads of
// AGENTRY_FORGE_HOST (old single-underscore) and AGENTRY_FORGE__DEFAULT_HOST
// (new figment-conventional double-underscore) outside the typed ForgeConfig.
//
// Spec source: specs/concepts/configuration.md ## ForgeConfig
//   "Env-name mapping is figment-derived: default_host is set via
//    AGENTRY_FORGE__DEFAULT_HOST (or agentry.toml [forge] default_host).
//    MIGRATION note: the old single-underscore form AGENTRY_FORGE_HOST is no
//    longer recognized."
//
// Rationale: two sites previously read AGENTRY_FORGE_HOST directly via
// std::env::var — captain.rs (forge_host_from_env) and dashboard views.rs —
// bypassing the typed Config and violating the Configuration H1 invariant (load
// once at startup, hold immutably). After routing both onto ForgeConfig.default_host
// and migrating the env name to the figment-conventional double-underscore form
// (AGENTRY_FORGE__DEFAULT_HOST), no literal strings remain in production source.
// This fence prevents reintroduction in either name form.
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str. Each
// std::env::var("AGENTRY_FORGE_HOST") or std::env::var("AGENTRY_FORGE__DEFAULT_HOST")
// call yields a :Literal whose value matches the pattern below.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may reference
//   these env names freely.

MATCH (l:Literal)
WHERE l.value =~ '^AGENTRY_FORGE_HOST$|^AGENTRY_FORGE__DEFAULT_HOST$'
  AND l.is_test = false
RETURN l.value, l.crate, l.file, l.line
