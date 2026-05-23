// arch-ban-watchdog-env-literal.cypher — ban direct std::env::var reads of
// AGENTRY_WATCHDOG__* env names outside the typed WatchdogConfig.
//
// Spec source: specs/concepts/configuration.md ## WatchdogConfig
//   "No string literals for these env names exist in production source."
//
// Rationale: watchdog.rs previously read AGENTRY_WATCHDOG__TICK_SECONDS,
// AGENTRY_WATCHDOG__JUDGE_API_URL, AGENTRY_WATCHDOG__JUDGE_MODEL,
// AGENTRY_WATCHDOG__STUCK_THRESHOLD, and
// AGENTRY_WATCHDOG__DISTINCT_PAYLOAD_THRESHOLD directly via std::env::var
// inside Watchdog::new_default, bypassing the typed Config and violating the
// Configuration H1 invariant (load once at startup, hold immutably). After
// centralizing into WatchdogConfig, figment auto-populates from the same env
// names — no literal strings remain in production source. This fence prevents
// reintroduction.
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str. Each
// std::env::var("AGENTRY_WATCHDOG__*") call yields a :Literal whose value
// matches the pattern below.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may reference
//   these env names freely.

MATCH (l:Literal)
WHERE l.value =~ '^AGENTRY_WATCHDOG__.*'
  AND l.is_test = false
RETURN l.value, l.crate, l.file, l.line
