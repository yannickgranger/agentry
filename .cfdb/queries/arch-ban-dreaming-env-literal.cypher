// arch-ban-dreaming-env-literal.cypher — ban direct std::env::var reads of
// AGENTRY_DREAMING__* env names outside the typed DreamingConfig.
//
// Spec source: specs/concepts/configuration.md ## DreamingConfig
//   "No string literals for these env names exist in production source."
//
// Rationale: orchestratord previously read AGENTRY_DREAMING__ENABLED,
// AGENTRY_DREAMING__ROUTINE_CRON, and AGENTRY_DREAMING__IDLE_SECONDS
// directly via std::env::var, bypassing the typed Config and creating
// split-brain against the Configuration H1 spec (load once at startup,
// hold immutably). After centralizing into DreamingConfig, figment
// auto-populates from the same env names — no literal strings remain in
// production source. This fence prevents reintroduction.
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str. Each
// std::env::var("AGENTRY_DREAMING__*") call yields a :Literal whose value
// matches the pattern below. The anchored regex matches any literal starting
// with AGENTRY_DREAMING__.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may reference
//   these env names freely.
// - Regex matches only the three specific names centralized in this slice
//   (ENABLED, ROUTINE_CRON, IDLE_SECONDS). Other AGENTRY_DREAMING__ vars
//   (e.g. CLUSTER_WINDOW_SECONDS) are handled in later slices.

MATCH (l:Literal)
WHERE l.value =~ '^AGENTRY_DREAMING__(ENABLED|ROUTINE_CRON|IDLE_SECONDS)$'
  AND l.is_test = false
RETURN l.value, l.crate, l.file, l.line
