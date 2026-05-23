// arch-ban-git-operator-envelope-rename.cypher — ban field names on the
// three git-operator envelope structs that deviate from the canonical
// briefing-envelope shape.
//
// Spec source:
//   specs/concepts/git_operator.md ## Conformist relationship to the briefing envelope
//     "The risk it carries is envelope field-name drift from the canonical
//     shape, fenced separately." (G4-fence drain, ratified in
//     specs/_temp/coder-precommit-gaps.ratified.md row G4 CONFORMIST_MARKER)
//   specs/concepts/briefing.md ## Bundle, Brief and Payload H2 ownership
//     The three structs below are the canonical H2 owners of the briefing
//     envelope shape in the git-operator bounded context; equivalence is
//     enforced by graph-specs concept equivalence.
//
// Rationale: the git-operator deserialises its stdin envelope from JSON
// produced by the orchestrator. The orchestrator writes the envelope using
// orchestrator_types::{Bundle, Brief, Payload} (the *upstream* canonical
// shape). The git-operator reads it using coder_precommit::git_operator
// structs. If a field on the git-operator side is renamed — e.g. `id`
// renamed to `brief_id`, `payload` renamed to `data` — serde silently
// fails to populate the field and the git-operator sees a default or
// panics at runtime. There is no compile-time protection against this
// because the two sides are decoupled by a JSON wire boundary.
//
// LEGITIMATE BOUNDARY:
//   Only the three named structs are the canonical conformist site for the
//   git-operator envelope. No other struct in the workspace carries an
//   id+payload pair that the canonical envelope routes through.
//
// Mechanism: cfdb exposes struct fields via (:Item)-[:HAS_FIELD]->(:Field).
// This rule is option (a) — direct field-set comparison — expressed as a
// negative match: it returns any field on one of the three structs whose
// name is NOT in the allowed set for that struct. A rename makes the old
// name disappear and a new unexpected name appear; the new name is what
// fires this rule.
//
// Field contracts enforced:
//   Bundle  — fields == exactly {"brief"}
//   Brief   — fields == exactly {"id", "payload"}
//   Payload — fields ⊆ allowed set {"target_repo", "base_branch", "pr_title",
//             "pr_body", "commit_message", "forge_host"} (additional
//             #[serde(default)] optionals not yet extracted by cfdb are
//             tolerated; only the required wire-field names are fenced)
//
// Zero existing violations confirmed pre-merge:
//   cfdb extract --workspace /workspace --db /tmp/cfdb-gate --keyspace agentry && \
//   cfdb violations --db /tmp/cfdb-gate --keyspace agentry \
//     --rule .cfdb/queries/arch-ban-git-operator-envelope-rename.cypher
//   → violations: 0 (verified 2026-05-23 on develop tip)

MATCH (n)-[:HAS_FIELD]->(f)
WHERE n.qname IN [
    "coder_precommit::git_operator::Bundle",
    "coder_precommit::git_operator::Brief",
    "coder_precommit::git_operator::Payload"
  ]
  AND NOT (
    (n.qname = "coder_precommit::git_operator::Bundle"
      AND f.name IN ["brief"])
    OR
    (n.qname = "coder_precommit::git_operator::Brief"
      AND f.name IN ["id", "payload"])
    OR
    (n.qname = "coder_precommit::git_operator::Payload"
      AND f.name IN ["target_repo", "base_branch", "pr_title",
                     "pr_body", "commit_message", "forge_host"])
  )
RETURN n.qname AS struct, f.name AS unexpected_field
