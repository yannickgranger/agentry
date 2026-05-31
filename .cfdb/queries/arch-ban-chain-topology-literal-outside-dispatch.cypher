// arch-ban-chain-topology-literal-outside-dispatch.cypher — ban
// re-declaration of the chain-trigger topology literal
// `agentry-sleeptime-v0` outside `dispatch_on_landing.rs`.
//
// Rationale: the const `INTENT_INDEXER_TOPOLOGY` is declared at
// `crates/orchestrator-runtime/src/dispatch_on_landing.rs:72` and
// consumed both in the recursion guard (L423 `brief.topology.name ==
// INTENT_INDEXER_TOPOLOGY`) and in the emitter (L462
// `VersionedRef::new(INTENT_INDEXER_TOPOLOGY, 1)`). Both consumers
// MUST read the SAME literal — a re-declaration anywhere else in the
// workspace silently bypasses the recursion guard (per
// `specs/concepts/orchestration.md ## ChainTriggerEmission` and #1082).
//
// Tests reference the const symbol via `use ... INTENT_INDEXER_TOPOLOGY`;
// they do NOT duplicate the string literal, so they are not allowlisted.
//
// Future chain-trigger topologies (composer, dreaming, lessons-indexer)
// MUST follow the same single-declaration pattern; this rule is extended
// by appending the new topology literal to the WHERE clause when each
// lands.
//
// INV-back-link: <none — orchestration.md ## ChainTriggerEmission is
//   prose-only at H2 level; the per-INV bijection rule covers
//   brief_lifecycle / brief_state_stream only at present>
//
// Cross-references: CLAUDE.md ## Methodology (fence-mandatory clause);
// `feedback_no_tech_debt_for_speed.md`; #1156 (issue this fence closes
// the deferred half of); #1082 (recursion guard).
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value = 'agentry-sleeptime-v0'
  AND NOT l.file =~ '.*/dispatch_on_landing\\.rs$'
RETURN l.value, l.crate, l.file, l.line
