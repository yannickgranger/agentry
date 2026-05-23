// arch-ban-seed-env-literal.cypher — ban direct std::env::var reads of
// AGENTRY_SEED_* env names (both old single-underscore and new double-underscore
// forms) outside the typed SeedConfig.
//
// Spec source: specs/concepts/configuration.md ## SeedConfig
//   "No string literals for these env names exist in production source."
//
// Rationale: seed.rs previously read AGENTRY_SEED_ROLES_DIR,
// AGENTRY_SEED_TOPOLOGIES_DIR, and AGENTRY_SEED_PACKS_DIR directly via
// std::env::var inside private path-resolver helpers (seed_roles_dir,
// seed_topologies_dir, seed_packs_dir), bypassing the typed Config and violating
// the Configuration H1 invariant (load once at startup, hold immutably). After
// centralizing into SeedConfig and migrating env names to the double-underscore
// figment convention (AGENTRY_SEED__ROLES_DIR etc.), figment auto-populates from
// the new names — no literal strings remain in production source. This fence
// prevents reintroduction in EITHER form.
//
// Mechanism: cfdb extracts string :Literal nodes from syn::Lit::Str. Each
// std::env::var("AGENTRY_SEED_*") call yields a :Literal whose value matches
// the pattern below. The regex matches both the old single-underscore form
// (AGENTRY_SEED_ROLES_DIR) and the new double-underscore form
// (AGENTRY_SEED__ROLES_DIR) — figment derives the new form from struct field
// names so no literals remain after the migration.
//
// Filters:
// - l.is_test = false — production source only; test fixtures may reference
//   these env names freely.

MATCH (l:Literal)
WHERE l.value =~ '^AGENTRY_SEED_.*'
  AND l.is_test = false
RETURN l.value, l.crate, l.file, l.line
