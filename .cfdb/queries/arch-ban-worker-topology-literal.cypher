// arch-ban-worker-topology-literal.cypher — ban re-declaration of worker
// topology literals `agentry-self-host-v0` and `agentry-bugfix-v0` outside
// the planner module.
//
// Rationale: the consts `DEFAULT_CHILD_TOPOLOGY` and `BUGFIX_CHILD_TOPOLOGY`
// are declared at `crates/agentry-role-runtime/src/planner.rs` and are the
// single authoritative source for these topology names (per
// `specs/concepts/agent_contract.md ## PlannerPayload`). All consumers
// MUST reference the same literal — a re-declaration anywhere else in the
// workspace silently diverges from the canonical value, causing child briefs
// to target the wrong topology undetected. Same failure class as
// `arch-ban-chain-topology-literal-outside-dispatch.cypher` (#1082).
//
// LEGITIMATE BOUNDARY (exempted by file exclusion):
//   crates/agentry-role-runtime/src/planner.rs — defines
//   DEFAULT_CHILD_TOPOLOGY and BUGFIX_CHILD_TOPOLOGY, the only permitted
//   location of these literals.
//
// Tests are exempted via l.is_test = false; test files that reference these
// topology names should do so via the exported const symbols, not string
// literals.
//
// Cross-references: CLAUDE.md ## Methodology (fence-mandatory clause);
// `specs/concepts/agent_contract.md ## PlannerPayload`;
// `arch-ban-chain-topology-literal-outside-dispatch.cypher` (precedent).
//
// Zero violations confirmed pre-merge: the only src occurrences of either
// literal after the REPLACE pass are in planner.rs (the allowed source).
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE (l.value = 'agentry-self-host-v0' OR l.value = 'agentry-bugfix-v0')
  AND l.is_test = false
  AND NOT l.file =~ '.*/planner\\.rs$'
RETURN l.value, l.crate, l.file, l.line
