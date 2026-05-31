# docs/

This index lists every doc under `docs/` with a one-or-two-sentence purpose statement. New docs MUST add an entry here in the same PR they are added — orphan docs are a recurring failure mode and the index is the structural fence against it.

## Top-level

- `PROPOSAL.md` — Original 2026-04-23 archaeology-synthesis proposal that seeded agentry. Read for the motivation behind the orchestrator-v2 shape; not an authoritative roadmap (the M0–M9 framing is retired).
- `dogfood-protocol.md` — How to plan, dispatch, observe, and respond to briefs in `agentry-self-host-v0`. Read before authoring any brief on `yg/agentry`.
- `captain-doctrine.md` — Operator protocols beyond brief dispatch — currently the redeploy protocol after merging briefs that touch the daemon, captain CLI, orchestrator CLI, or role-runner binaries. Read before merging such briefs.
- `architectural-control-loop.md` — How non-trivial features traverse the council → spec → brief → ship pipeline so architectural correctness becomes a CI fence. Read before opening a council or scoping a non-trivial feature.
- `context-map.md` — Cross-context relationships extracted from specs/concepts/ during the 2026-05-23 concept-extraction drain (PR #861). Records published_language / conformist / ACL / shared_kernel patterns between bounded contexts. Read when designing new inter-context interactions or when a new H4 with cross-context content is added to specs/concepts/.
- `substrate-isolation-and-profile.md` — How a brief's container is assembled and how each target_repo declares its competence via `.agentry/profile.toml`. Read when changing role JSONs, packs, or profile contracts.
- `security-trust-model.md` — Security doctrine extracted from secrets.md during the 2026-05-23 concept-extraction drain (PR #861). Cross-cutting forbidden patterns and trust boundaries. Read when designing secret-handling, token-passing, or sensitive-payload flows.
- `spec-concept-extraction.md` — Methodology for surfacing latent spec content (H4 prose, "(not enforced by graph-specs)" sections) into a council worklist, deliberating ownership, restructuring code in place, then widening the gate. Read before running a corpus-wide spec extraction or proposing a new gate rule.
- `ubiquitous-language.md` — Cross-cutting domain-language doctrine extracted during the 2026-05-23 concept-extraction drain (PR #861). Canonical term choices and synonym bans that serve multiple bounded contexts. Read when adding new types or refactoring names that might collide with established vocabulary.
- `public_api_allowlist.toml` — Allowlist of pub items exempt from the role-runtime precommit gate. Edited by briefs that intentionally expand the public surface; consumed at runtime by the coder role.

## Subdirectories

- `roadmap/` — The agentry roadmap set in chronological order (current / next / next-next) plus the Fleet Intelligence Substrate design doc. See `roadmap/README.md` for the ordered index. Read before any direction-setting discussion; the active roadmap is bound to dispatch priority by `CLAUDE.md ## Active roadmap`.
- `forensics/orphan_pattern.md` — Catalogued cases of substrate orphans and verdict divergence collected for the lifecycle FSM EPIC (#246). Cited in code (daemon.rs, reaper_ports.rs) as rationale for the resume-on-restart and reaper paths.
- `conventions/split_brain_caller_check.md` — Convention forbidding new pub items that have zero callers. Enforced by `FenceKind::CallersZero` in `agentry-role-runtime`; this doc is the human-readable explanation.
- `conventions/test_separation.md` — Convention forbidding `#[cfg(test)]` blocks inline in `src/`. Enforced by `.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher`; this doc is the human-readable explanation.

## Working drafts (DRAFT — not ratified, council-pending)

Dated captures of settled operator + Captain design conversations. Each is a council *input*, not binding doctrine; promotion into `specs/concepts/` requires a council + spec PR per `CLAUDE.md ## Spec-first discipline`. Listed here so they are not orphans.

- `2026-05-28-memory-architecture.md` — Decompose memory by **authority** (source-of-truth × visibility, layers L1–L6), not by temperature. The disaster shape (authoritative + opaque + opinion) and why "facts, not opinions" is load-bearing. Companion to `roadmap/next-next-admiral-captain-hierarchy.md ## N5`.
- `2026-05-31-doc-and-memory-doctrine.md` — Generalises the authority axis from memory to all documentation: **two planes** (agent = memory≡docs, authority-organised; human = narrative projection, consistency-gated), **chinese-wall** multi-tenancy with agentry as tenant #0, and the "limit the sources, don't prune later" pillar as a corollary of the authority cut. Read before any documentation-structure or memory-substrate proposal.
