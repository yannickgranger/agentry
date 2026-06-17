// arch-ban-keepassxc-cli-outside-secrets.cypher — ban the literal
// `"keepassxc-cli"` in production source outside the one provisioning-secrets
// adapter file that legitimately shells it, so that arbitrary application code
// cannot invoke the keepassxc CLI directly and fan a credential-resolution
// process out across the codebase.
//
// Spec source: `specs/concepts/provisioning.md ## KeepassxcSecretSource` +
// RFC-provisioning-bounded-context.md §6.1 — "the single fenced `keepassxc-cli`
// call site (one cfdb rule, zero existing violations confirmed, mirroring the
// podman-literal fence)".
//
// Rationale: the keepassxc database is unlocked by a key-file ALONE
// (`--no-password --key-file`), so every `keepassxc-cli` invocation handles a
// bare bearer credential and returns the plaintext secret on stdout. The
// `KeepassxcSecretSource` adapter owns that handling — the 0600 stat-refusal on
// the key-file + kdbx, the `--attributes Password` extraction, and the
// zeroize-after-extraction of the stdout buffer. A second call site elsewhere
// would bypass those invariants and is a credential-handling split-brain. Backend
// selection must also route through one place: a future swap to sops / vault /
// TPM is an additional `SecretSource` adapter, not a string-replace across
// callsites.
//
// Mechanism: cfdb's RFC-041 `:Literal` exact-equality match on the value
// `"keepassxc-cli"` in production scope (`is_test = false`). Every
// `Command::new("keepassxc-cli")` emits a `syn::Lit::Str` node with that value.
// Comments and doc-comments mentioning keepassxc-cli are NOT `:Literal` nodes and
// are not matched.
//
// LEGITIMATE BOUNDARY (exempted below): the one adapter file that owns the
// keepassxc backend — `crates/provisioning-secrets/src/keepassxc.rs`. The literal
// occurrence there IS the adapter's exercise of its credential-resolution role,
// isolated to its own file (mirroring `spawner.rs`'s isolation of the `"podman"`
// literal) so the rest of `provisioning-secrets` carries no keepassxc process
// literal.
//
// Pre-landing fix list (must be in the same PR that lands this rule):
//   None. Zero `:Literal` occurrences of `"keepassxc-cli"` existed on develop
//   before this slice (confirmed: the only pre-existing `keepassxc-cli` mentions
//   were in doc-comments, not string literals). The single string literal lands
//   in the exempted adapter file in this same slice.
//
// Doctrine note: this is a STRUCTURAL ownership declaration (one adapter owns the
// keepassxc process surface), not a baseline / allowlist / ratchet against
// pre-existing violations. NEW non-adapter production code that shells
// keepassxc-cli is the violation this prevents.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-keepassxc-cli-outside-secrets.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value = 'keepassxc-cli'
  AND l.is_test = false
  AND NOT l.file =~ '.*provisioning-secrets/src/keepassxc\\.rs$'
RETURN l.file, l.line, l.col
