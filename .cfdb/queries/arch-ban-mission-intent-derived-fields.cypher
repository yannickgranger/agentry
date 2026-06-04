// arch-ban-mission-intent-derived-fields.cypher — ban any derived field
// (progress / in_flight / candidate_space) on the persisted MissionIntent seed.
//
// Spec source: specs/concepts/mission.md ## MissionIntent
//   ("carries no derived field ... never frozen into the durable seed").
// RFC source: docs/rfc/RFC-captain-mission-and-valuation-seam.md §4 (Fence).
// INV-back-link: INV-mission-intent-no-derived-fields
//
// Rationale: MissionIntent is the only durable surface; MissionState is the
// re-derived projection. Freezing progress/in_flight/candidate_space onto the
// persisted seed would make derived state authoritative and un-recomputable —
// the "no durable opinion store" violation §4 forbids. Zero existing
// violations confirmed at authoring (MissionIntent is net-new in this PR).
//
MATCH (n)-[:HAS_FIELD]->(f)
WHERE n.qname = "orchestrator_types::mission::MissionIntent"
  AND f.name IN ["progress", "in_flight", "candidate_space"]
RETURN n.qname AS struct, f.name AS banned_field
