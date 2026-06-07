// arch-ban-role-name-literal-in-types.cypher — ban operational role-name /
// role-kind string literals from `orchestrator-types` production source.
//
// Spec source: `docs/rfc/RFC-role-classification-inversion.md` §4 (the fence
// "no role-name/kind string literal in `orchestrator-types`") + §6 S4 (the
// slice that deletes `lifecycle::role_kind` and locks this rule), and §2
// (the SRP defect: `role_kind` fused the *verification* and *operational*
// axes onto a stringly-typed catalog living in the most-stable core crate).
//
// Rationale: S1–S3 drained every operational `role_kind` caller (intake
// coverage, the translator, the spawner profile-pack selection) and S4
// deletes the `lifecycle::role_kind` function itself. The classifier was a
// hand-maintained prefix table — `"coder-"`, `"ac-verifier-"`,
// `"behavior-anchor-verifier-"`, `"verifier-"`, `"reviewer-"`,
// `"shipper-agentry"`, `"ci-watcher-agentry"`, `"preflight-criterion"` —
// baked into `orchestrator-types`, the crate that must stay maximally
// stable. Re-introducing any such role-name string literal in this crate
// re-encodes the deleted catalog and reintroduces the SRP/OCP coupling the
// RFC removed: the core would once again know the fleet's role roster, and a
// new role name would force a core recompile. The portable substitute is
// role *data* (`AgentRole.verified_anchor_kinds`, role identity at the call
// site) resolved where the role is spawned — never a role-name string in the
// type crate.
//
// Homonym guard: this matches `:Literal` nodes (`syn::Lit::Str`) only — NOT
// the `RoleSpec.role_kind: RoleRef` field (a struct field, not a literal),
// which is a live, unrelated concept (RFC §8) and is deliberately untouched.
// Doc comments are not `:Literal` nodes either, so the role-name *examples*
// remaining in `lifecycle.rs` / `registry`-doc prose do not match.
//
// Mechanism: cfdb models `:Literal` nodes for string literals with `crate`,
// `file`, `is_test` attributes. This rule matches a production
// (`is_test = false`) literal in `orchestrator-types` whose value is, or
// begins with, one of the drained role families.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-role-name-literal-in-types.cypher
//
// Expected: 0 violations on a clean tree (post-S4). Any row is a violation.

MATCH (l:Literal)
WHERE l.crate = 'orchestrator-types'
  AND l.is_test = false
  AND l.value =~ '((coder-|ac-verifier-|behavior-anchor-verifier-|verifier-|reviewer-|preflight-criterion).*|shipper-agentry|ci-watcher-agentry)'
RETURN l.file, l.line, l.col, l.value
