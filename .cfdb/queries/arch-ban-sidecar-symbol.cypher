// arch-ban-sidecar-symbol.cypher — ban any non-test source symbol whose name
// reintroduces the dissolved `sidecar` concept (RFC-uniform-workload-members §2/§4).
//
// Context: the `sidecar` concept was dissolved. A `Batch` is N uniform container
// `members`, one designated `primary`; the only per-member distinction is which
// member the daemon feeds the brief bundle to and reads events from — *interaction*,
// not type. The bespoke realization (`reconcile_declared_sidecars`,
// `spawn_declared_sidecar`, `await_sidecar_ready`, `declared_sidecar_name`,
// `DeclaredSidecarGuard`) and the earlier `SidecarSpec` type are gone; a non-primary
// member is realized through the ONE uniform container path (`container_base_args`),
// never a "sidecar". This fence makes the dissolve permanent: any source Item
// (fn / struct / enum / method / const / …) whose qname carries `sidecar` (any case)
// is a re-introduction of the retired concept and MUST be rejected.
//
// SCOPE: cfdb indexes only non-test src Items, so this catches production
// re-introduction. The `is_test = false` clause is belt-and-suspenders.
//
// LEGITIMATE SURVIVOR (not an Item qname, so not matched): the wire-compat
// `#[serde(alias = "sidecars")]` on `AgentRole.members` is a serde ATTRIBUTE
// (a Literal), not a symbol — old role JSON still deserializes while the concept
// stays dissolved. The historical RCA filename `brf_work_raqsidecar_c_sidecar_spawn.md`
// and the `RFC-ra-query-sidecar-semantic-index.md` RFC are docs, not Items.
//
// Cross-references: CLAUDE.md ## Methodology (fence-mandatory clause);
// RFC docs/rfc/RFC-uniform-workload-members.md §2/§4;
// specs/concepts/provisioning.md ## BatchSpec; specs/concepts/spawner.md ## MemberGuard.
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (i:Item)
WHERE i.qname =~ "(?i).*sidecar.*"
  AND i.is_test = false
RETURN i.qname, i.crate, i.kind, i.file
