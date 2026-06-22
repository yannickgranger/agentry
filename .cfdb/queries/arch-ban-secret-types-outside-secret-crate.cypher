// arch-ban-secret-types-outside-secret-crate.cypher — the Secret hexagon owns
// its port, carrier, and failure vocabulary in exactly one place. Ban any
// top-level definition of `SecretSource`, `RedactedPassword`, or `SecretError`
// outside `crates/secret/src/` so the lifted hexagon's contract cannot regrow a
// second home in the `provisioning` engine (or anywhere else) under the same name.
//
// Spec source: `specs/concepts/secret.md` (## SecretSource / ## RedactedPassword
// / ## SecretError) + `RFC-unifying-iac.md` §4 (the Secret hexagon) / §20.5 (the
// Wave-0 lift) / §20.6 (per-slice deletion is fenced un-regrowable).
//
// Rationale: `RedactedPassword`/`SecretError`/`SecretSource` were defined in
// `provisioning/src/secrets.rs` and consumed across ~20 sites; the lift moves the
// canonical definition into the `secret` hexagon crate and leaves a re-export in
// `provisioning` so consumers do not move. A re-export is a `pub use` (not a
// `struct`/`enum`/`trait` declaration) and is NOT matched by this rule. A NEW
// `struct RedactedPassword` / `enum SecretError` / `trait SecretSource` anywhere
// outside the hexagon is the regrowth this prevents — a second redaction carrier
// or resolution port is a credential-handling split-brain. The adapters
// (`FileSource`, `KeepassxcSecretSource`) are distinct types and are unaffected.
//
// Mechanism: cfdb's `:Item` match on a top-level type declaration. The `::`
// boundary in each pattern anchors the exact concept name (a `FooSecretError`
// type does not match `.*::SecretError$`). The kind filter excludes impl
// members; `i.file =~ '.+'` excludes `use` imports / re-exports (which cfdb
// records as Items with a null source location that fails the match) — a consumer
// importing the hexagon's port is fine; only a second *declaration* is a violation.
//
// Pre-landing fix list (same PR that lands this rule): the canonical definitions
// move from `provisioning/src/secrets.rs` (deleted) into `crates/secret/src/lib.rs`
// in this slice. Zero `:Item` definitions of these three names exist outside
// `crates/secret/src/` after the move (confirmed by the cfdb run in this PR).
//
// Doctrine note: a STRUCTURAL ownership declaration (one hexagon owns the secret
// port/carrier/error), not a baseline / allowlist / ratchet.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-secret-types-outside-secret-crate.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (i:Item)
WHERE i.kind IN ['struct', 'enum', 'trait']
  AND i.file =~ '.+'
  AND (i.qname =~ '.*::RedactedPassword$'
    OR i.qname =~ '.*::SecretError$'
    OR i.qname =~ '.*::SecretSource$')
  AND NOT i.file =~ '.*/crates/secret/src/.*'
RETURN i.qname, i.kind, i.file, i.line
