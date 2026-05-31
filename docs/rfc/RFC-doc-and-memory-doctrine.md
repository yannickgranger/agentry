# RFC: Documentation & Memory Doctrine — two planes, one authority axis, chinese walls

Status: **DRAFT (for council)** — round 1 pending.
Author: captain (Claude), 2026-05-31.
Companion draft (the full model): `docs/2026-05-31-doc-and-memory-doctrine.md`.
Predecessor (memory half): `docs/2026-05-28-memory-architecture.md`.
Decision driver: operator — *"documentation is load-bearing for the fleet to know what it does"*; *"limit the sources, don't prune later"*; *"facts, not opinions"*; agentry is **open-source and multi-project**, and **needs chinese walls between projects (agentry being itself a project)**.

## 0. The requirement (non-negotiable framing)

The fleet's instinct — and every SOTA agent-memory product — organises knowledge by **temperature** (hot/warm/cold) and treats documentation and memory as separate concerns. The operator's standing rules invert both:

- **For an agent, memory and documentation are one substrate** — knowledge fetched to act. The cut that governs *safety* is **authority** (source-of-truth × who curates), not temperature. (Established for memory in the 2026-05-28 doc; this RFC generalises it to all docs.)
- **For a human, they are not the same** — a human needs narrative orientation, a genuinely separate plane.
- **Sources must be limited at write time, not pruned later** — anything derivable is a query, not a file; opinions are banned, not archived.
- **Projects are chinese-walled** — agentry runs many fleets in parallel and is itself one project; cross-project contamination is a first-class hazard.

This RFC does not invent mechanism; it ratifies an organising axis and names the few fences that make it enforceable rather than prose.

## 1. Propositions to ratify

Each lens returns a verdict (ACCEPT / ACCEPT-WITH-AMENDMENT / CONTEST) per proposition, with rationale.

- **P1 — Memory ≡ documentation for agents, governed by the authority axis (L1–L6).** Promote the 2026-05-28 model from "memory" to the general agent-plane documentation doctrine. The agent plane lives in `specs/concepts/` (L2), `.cfdb/` (fences), Redis/Meilisearch (L1, per-`<slug>`).
- **P2 — Two planes split by consumer.** Agent plane (authority-organised) vs human plane (narrative). Physically separate artifacts; same source of truth.
- **P3 — The human plane is a consistency-gated projection.** A human-plane doc declares `derives-from: specs/concepts/X.md#H2` front-matter; `scripts/arch-check.sh` fails on (a) an anchor that no longer resolves, or (b) a cited anchor whose content moved without the human doc being re-touched. This is the human analogue of graph-specs↔code equivalence. Docs with no `derives-from` are pure orientation, exempt but flagged "ungated".
- **P4 — Chinese walls enforced at the substrate, not by convention.** Walled per-tenant: `specs/concepts`, `.cfdb`, lessons, memory, `intents`/`history`, trace, human docs. Crosses the wall: binaries (cfdb, graph-specs), skill catalog, composer/verifier, commandant doctrine, this doctrine. Enforcement: spawner/executor scope + `<slug>`-keyed Redis/Meilisearch. **agentry = tenant #0**, walled identically; its human plane is the public OSS face.
- **P5 — "Limit the sources" = the derivability test, applied at authoring time.** Re-derivable → L1 role, never a file. Fact/contract, not derivable → L2, authored once, gated. Opinion → banned. No durable artifact escapes this test.
- **P6 — Deliberation scaffolding is ephemeral.** Drafts, council per-lens verdicts, dry-run findings, discovery snapshots do not land in a durable plane; they emit to trace/Redis. Only the synthesised RFC + spec persist. (Note the recursion: this council's own transcripts are bound by P6.)
- **P7 — The methodology tier is the apex memory home (flagged, may spin to its own RFC).** The fleet stores failure-*facts* (`LessonKind`) but has no library of scored, reusable methods and no method→skill graduation. P7 asserts the tier should exist; its mechanism (scoring, graduation gate) is deferred to a dedicated RFC if the council agrees it exceeds this one's scope.

## 2. Verifiability gate (what becomes a fence vs prose)

Per `docs/architectural-control-loop.md`, a doctrine that no tool can check is prose, not a fence. Mapping:

| Proposition | Enforceable by | Prose-only residue |
|---|---|---|
| P1 authority layering | graph-specs (L2 ↔ code) already; cfdb for L1 derivation | "which layer" is an authoring judgment |
| P3 human-plane gate | **NEW `arch-check.sh` stanza** (anchor existence + freshness) reusing the SpecConcept resolver | "is the narrative *good*" stays human |
| P4 chinese walls | substrate (executor scope, `<slug>` keys) + a cfdb/arch-check ban on cross-tenant path literals | trust that the substrate is configured right |
| P5 derivability | a review checklist + (candidate) a cfdb rule flagging new durable docs with no `derives-from`/spec anchor | the judgment "is this derivable" |
| P6 ephemerality | a CI check that `council/`,`*-discovery.md` are absent from durable paths (or git-ignored) | — |

The council MUST, per the control-loop verifiability gate, mark any ratified invariant it agrees on as either *mechanizable* (file the fence) or *explicitly prose-only*.

## 3. Open questions (the council pronounces)

1. **council-artifact home** — does P6 (ephemeral) win, or does the repo keep `council/<feature>/synthesis.md` as cited RFC provenance (current practice)? These conflict; resolve.
2. **P3 strictness** — hard-fail on stale `derives-from` (couples every contract change to a human-doc re-read) vs warn + drift-audit sweep.
3. **P7 scope** — in this RFC or a dedicated methodology RFC? And what is the scoreable outcome that graduates a method to a skill?
4. **`.agentry/profile.toml`** — minimum viable schema (slug, opted-in group templates, competence/toolchain) and its gate. Is it agent-plane L2 in the *target* repo?
5. **human-plane bounded-context discipline** — does the human plane need its own DDD treatment, or is "projection of an agent-plane concept" sufficient structure?

## 4. Lens routing

Per `docs/architectural-control-loop.md` (drop quant-trader — no money path):

| Lens | Charge |
|---|---|
| **ddd-specialist** | Two planes as bounded contexts; the `archivist` homonym (already flagged); does "memory≡docs" unify or blur; tenant-as-bounded-context; P2/P4/P5 ownership |
| **clean-arch** | Plane separation as layering; dependency direction (human plane depends on agent plane, never inverse); the consistency-gate as the dependency rule; P3 |
| **solid-architect** | SRP (CLAUDE.md doing 3 jobs), ISP (planes serve distinct consumers), cohesion of the derivability test; P1/P5 |
| **rust-systems** | What is actually mechanizable (P3 stanza, P4 substrate enforcement, P6 CI check); feasibility + cost; the `<slug>` wall |
| **llm-behavior + business-domain** | Agent-as-consumer; opinion-ban + determinism (idempotent restart); the commandant/officer/tenant domain; P1/P6/P7 safety |

## 5. Process

draft (PR #1475) → **this RFC** → council r1 (lens verdicts + synthesis) → coder dry-runs (probe P3/P4/P6 mechanisms for contradictions/blockers) → council r2 (resolve contested + dry-run findings) → final RFC → cascade via `specs/concepts/` + `.cfdb/` + arch-check. Promotion into binding doctrine is the final-RFC → spec PR, per `CLAUDE.md ## Spec-first discipline`.

## Sources

- `docs/2026-05-31-doc-and-memory-doctrine.md` (the full model + §11 questions).
- `docs/2026-05-28-memory-architecture.md` (authority axis L1–L6).
- `docs/architectural-control-loop.md` (this process + the verifiability gate).
- `docs/roadmap/next-next-admiral-captain-hierarchy.md` (per-target ownership, ratified; N5).
- `specs/concepts/{lessons,dreaming,anchor_resolver}.md`.
