# RFC: Documentation & Memory Doctrine — two planes, one authority axis, chinese walls

Status: **COUNCIL-COMPLETE (2026-05-31)** — 5-lens round 1 + 3 dry-run probes + round-2 cross-lens resolution (unanimous on the single contested item). **Pending spec PR** per `CLAUDE.md ## Spec-first discipline`: promotion of the ratified propositions into `specs/concepts/` is the next step, gated on preconditions B1/B2 below.
Author: captain (Claude), 2026-05-31.
Companion (full model): `docs/2026-05-31-doc-and-memory-doctrine.md` — this RFC supersedes that draft's §10 (ratified-vs-proposed) and §11 (open questions).
Predecessor (memory half): `docs/2026-05-28-memory-architecture.md`.
Decision driver: operator — *"documentation is load-bearing for the fleet to know what it does"*; *"limit the sources, don't prune later"*; *"facts, not opinions"*; agentry is **open-source and multi-project** and **needs chinese walls between projects (agentry being itself a project)**.

## 0. Requirement (non-negotiable framing)

The fleet's instinct — and every SOTA agent-memory product — organises knowledge by **temperature** (hot/warm/cold) and treats documentation and memory as separate concerns. The operator's standing rules invert both:

- **For an agent, memory and documentation are one substrate** — knowledge fetched to act. The cut that governs *safety* is **authority** (source-of-truth × who curates), not temperature.
- **For a human, they are not the same** — a human needs narrative orientation: a genuinely separate plane.
- **Sources are limited at write time, not pruned later** — derivable → a query, never a file; opinions → banned, never archived.
- **Projects are chinese-walled** — agentry runs many fleets in parallel and is itself one project; cross-project contamination is a first-class hazard.

This RFC ratifies an **organising axis** and names the **few fences** that make it enforceable. It does not invent runtime mechanism; mechanism gaps are spun to dedicated follow-up RFCs (B3, P7).

## 1. Ratified propositions

All ACCEPTED by the council, with amendments folded in. Verdict provenance in §5.

### P1 — Memory ≡ documentation for agents, governed by the authority axis (L1–L6)
Promote the `2026-05-28` model from "memory" to the general **agent-plane documentation** doctrine. The agent plane lives in `specs/concepts/` (L2), `.cfdb/` (fences), Redis/Meilisearch (L1, per-`<slug>`).
- **Scope (amended):** the equivalence is **L1+L2 only** — the knowledge-to-act substrate a runner fetches mid-brief. **L3 continuity** (`save_state`, session states) and **L4 directives** (`feedback:*`, operator rules) are session-bootstrap state, **NOT documentation**, and are out of the plane model. This prevents `save_state` snapshots being filed as "docs".
- **Precondition (B1):** resolve the `LessonStatus`↔`CouncilVerdict` split-brain before promoting to a spec (a doctrine ratifying the authority axis cannot itself carry an L2 split-brain).

### P2 — Two planes, split by consumer
Agent plane (authority-organised) vs human plane (narrative). Physically separate artifacts; same source of truth.
- **Vocabulary (amended):** the planes are **rendering surfaces / a CQRS read-model projection within one bounded context**, NOT "two bounded contexts." The actual bounded contexts are the domain concepts in `specs/concepts/` (lessons, dreaming, briefing…). Reserve "bounded context" for those.
- **Migration (amended):** the split must **evict derivable content** — `CLAUDE.md`'s worked examples (brief/JSON skeletons) go to the skill catalog (L1-derivable), not into either plane. Relocating `CLAUDE.md` without eviction just moves the three-job problem.

### P3 — The human plane is a consistency-gated projection
A human-plane doc declares `derives-from: specs/concepts/X.md#Section` + `reviewed-at: YYYY-MM-DD` front-matter. Two checks, **resolved to different strictness** (round 2, unanimous):
- **Existence = HARD-FAIL.** `arch-check.sh` fails if a cited `## Section` no longer resolves. This is the real, ungameable dependency break (the cited contract is gone). It reuses the existing `SpecConcept` resolver as **Conformist** adoption (`anchor_resolver.md ## ResolverContext`) — the identical predicate brief-intake already hard-enforces; no new "doc-anchor" concept.
- **Freshness = WARN + `DriftFromSpec` sweep**, NOT hard-fail. Freshness asks "did a human re-read after the contract moved?" — unanswerable from artifacts and **gameable by a 1-line `reviewed-at` bump** (dry-run-confirmed). The only signal-clean variant needs a per-section content-hash store, which is a **banned ratchet**. Staleness routes to a `LessonKind::DriftFromSpec` lesson on the dreaming cadence → captain triage. (The earlier H2-granularity-hash proposal is moot once freshness leaves CI.)
- Docs with **no** `derives-from` are pure orientation (getting-started, tutorials): exempt, flagged "ungated".

### P4 — Chinese walls, enforced where they are actually structural
Walled per-tenant: `specs/concepts`, `.cfdb`, lessons, memory, `intents`/`history`, trace, human docs. Crosses the wall (shared law/machinery): cfdb + graph-specs binaries, skill catalog, composer/verifier, commandant doctrine, this doctrine. **agentry = tenant #0**, subject to the same template.
- **cfdb wall = STRUCTURAL** (ratified): the `<slug>` is a physical path component of the materialization root (`materialization.rs:54`, `anchor_resolver.rs:44`), so a cross-tenant read requires constructing a foreign path; `TargetRepo::slug` is strict/collision-resistant.
- **Meilisearch wall = CONVENTION-ONLY — tracked gap B3** (amended, sharpened by dry-run): the doctrine MUST NOT claim it is enforced. Today `spawner.rs:993` injects one shared `AGENTRY_MEILI__URL` and the runner reads the **master key** (`intent_indexer.rs:50-51`), which grants all-index access; the `<slug>` is derived from brief-payload `target_repo` (caller-supplied). **Shared master key + brief-supplied slug = zero access control.** A container can read/write any tenant's `intents-<slug>`/`lessons-<slug>`. The fix (per-tenant **scoped Meili API keys** injected instead of the master key — `target_repo.rs:4-7` already claims `TargetRepo` *is* the credential-scope key) is net-new infra in the quality-sensitive `spawner.rs` → **separate gap-RFC**, not this one.
- **Shared-law carries the opinion-ban (amended):** what crosses the wall (cross-fleet `CLAUDE.md`, this doctrine) is subject to the derivability + opinion test exactly as per-tenant specs are — the residual leak path.
- **Vocabulary (amended):** "tenant" (runtime isolation unit) ≠ "bounded context" (linguistic boundary); agentry is both, named separately.

### P5 — "Limit the sources" = the derivability test, at authoring time
Re-derivable → L1 role, never a file. Not derivable: **fact/contract → L2** (authored once, gated); **opinion → banned**.
- **Justification (amended):** the ban is **opinion-vs-fact, grounded in idempotent-restart determinism** — same (method + facts) → same reasoning; an opinion is mutable state that breaks determinism and accretes invisibly (L5/L6). Two cuts, not one. State the determinism rationale, not merely "not derivable".
- **Placement (amended):** lands as **step 0 of the pre-dispatch checklist**, not only at council time. The judgment stays prose-only (no zero-tolerance fence — orientation docs are legitimately exempt).

### P6 — Deliberation scaffolding is ephemeral
Drafts, per-lens verdicts, dry-run findings, discovery snapshots do not persist in a durable plane; they emit to trace/Redis. The synthesis **content** is durable L2 but lives in **`docs/rfc/`**, not `council/`. (This RFC carries its own council's synthesis inline per this rule — see §5.)
- **Fence (amended by dry-run):** the ban is the **whole tracked `council/` tree** — `git ls-files council/` non-empty → fail. The earlier narrow glob (`council/*/*-r*.md` + `target.md`) caught only 58 of 113 files (it missed the older flat `ddd.md` convention, all `dryrun-*`, all `_evidence/`). The `type:` front-matter field is unnecessary — the synthesis is identified by living in `docs/rfc/`. Verified the ban does not false-positive on a relocated synthesis (it is `council/`-anchored).
- **Migration = FORWARD-ONLY (amended by dry-run):** the workflow rule binds now (new councils emit to trace). The hard CI ban activates **only after a one-shot cleanup PR** migrates the existing tree, because: 113 files / ~26 provenance citations exist; **5 of 9 live syntheses have no `docs/rfc/` home** (would need authoring as RFCs first) and are cited by *specs*; a retroactive-now wipe would dangle spec citations, and a date/SHA grandfather would be a banned ratchet. The cleanup PR must also fix **2 pre-existing danglers** (`council/reviewer-fences/synthesis.md`, cited at `.audits/agentry-role-runtime/03-rfc.md:18,88`).

### P7 — Methodology tier — REMOVED from this RFC → dedicated RFC
Unanimous: ratifying "the tier exists" while deferring the scoring mechanism **itself ships the L5 disaster shape** (an unscored method store is authoritative + opaque + opinion). Spin to a dedicated RFC whose **first proposition is the re-derivable scoring mechanism** (`wins-this-class` from a re-tallyable outcome), landing as a NEW `specs/concepts/methodology.md` bounded context (NOT an extension of `lessons.md` — different invalidation physics, different consumers). The gap is real and acknowledged; the placeholder is the hazard.

## 2. Mechanization ledger (rust-systems + dry-runs authoritative)

| Item | Status | Mechanism |
|---|---|---|
| P3 existence | `[mechanizable — HARD-FAIL]` | `arch-check.sh` grep: every `derives-from: X.md#Section` resolves to a `## Section` ATX heading. Sub-second, no compile, no ratchet. |
| P3 freshness | `[warn — sweep]` | `LessonKind::DriftFromSpec` on the dreaming cadence. **No CI fence, no content-hash store.** |
| P4 cfdb wall | `[structural]` | path-isolated via `Materialization` (`materialization.rs:54`). |
| P4 Meili wall | `[gap B3]` | none today (shared master key). Fix = per-tenant scoped keys → separate RFC. cfdb `:Literal` ban on foreign-slug paths covers **Rust source only**, not bundle JSON / prompts (the actual crossing vector). |
| P6 ban | `[mechanizable]` | `git ls-files council/` non-empty → fail, **after** the one-shot cleanup PR. |
| P5 judgment | `[prose-only]` | pre-dispatch checklist step 0; no zero-tolerance fence. |

## 3. Preconditions and follow-ups

- **B1 (precondition for P1 spec promotion)** — resolve `LessonStatus` (`lessons.md`: Provisional/Accepted/Rejected) ↔ `CouncilVerdict` (`dreaming.md`: Promoted/Suppressed/Stale) split-brain. One transition, two vocabularies = `LessonKind::SplitBrain`.
- **B2 (precondition)** — resolve the `archivist` homonym at spec level: #611 archivist (dangerous L5 digest-store) must be re-scoped/superseded, and the L1 **doctrine-archivist** must land as a named `specs/concepts/` concept. The doctrine cannot claim a clean agent plane while the homonym is live.
- **B3 (follow-up gap-RFC)** — Meilisearch per-tenant scoped keys (close the wall). Until then, doctrine states the gap plainly.
- **P7 (follow-up RFC)** — methodology tier, scoring-mechanism-first, new `specs/concepts/methodology.md`.
- **P6 cleanup PR (follow-up)** — migrate/wipe `council/`, author the 5 un-homed syntheses as RFCs, fix the 2 danglers, then land the `git ls-files council/` ban.

## 4. Cascade plan (after spec PR)

`specs/concepts/` gains the agent-plane/human-plane concepts (names TBD at spec authoring) → `arch-check.sh` gains the P3 existence stanza → `CLAUDE.md` split (thin commandant + per-target) with derivable content evicted → P6 cleanup PR + ban → B3/P7 dedicated RFCs. Each step is its own vertical-slice PR; none bundle.

## 5. Decision log (council provenance — inline per P6)

**Process:** draft (`2026-05-31-doc-and-memory-doctrine.md`) → this RFC → 5-lens round 1 → 3 dry-run probes → round-2 cross-lens → this final. Per-lens verdict files and `target.md` were ephemeral (trace/conversation), not committed — this section is the durable provenance.

**Round 1 — lens verdicts (ddd, clean-arch, solid, rust-systems, llm-behavior+business-domain; quant-trader dropped, no money path):** P1/P2/P5 ACCEPT-with-amendment across the board; P3 mechanism resolved to git-log (no hash store) but **strictness contested** — clean-arch + solid for hard-fail (SDP: warn = no fence), llm-domain for warn (calibration trap); P4 ACCEPT with the Meili-convention finding (rust-systems); P6 three-way on synthesis durability, resolved via relocation to `docs/rfc/`; P7 unanimous spin-out. Blockers B1/B2 surfaced by ddd + solid; B3 by rust-systems.

**Dry-runs:**
- *DR1 (P3)* — confirmed the calibration trap mechanically (a 1-line `reviewed-at` bump flips STALE→FRESH); found the intrinsic file-granularity false-positive (`git log` can't see `## Section` boundaries) → freshness cannot be signal-clean without a banned content-hash. Existence is clean and precise.
- *DR2 (P4)* — confirmed and sharpened: **shared master key + brief-supplied slug = zero access control**; cfdb wall structural; fix = per-tenant scoped keys; separate RFC.
- *DR3 (P6)* — 113 `council/` files, ~26 citations, 2 pre-existing danglers, 5 syntheses with no RFC home → forward-only + cleanup PR; the narrow glob was wrong → whole-tree ban.

**Round 2 — cross-lens on P3 strictness:** clean-arch, solid, llm-domain **unanimously ACCEPT** the split (existence = hard-fail, freshness = warn + `DriftFromSpec` sweep). clean-arch's R1 H2-hash non-negotiable falls (moot once freshness leaves CI). No remaining contest.

## Sources

- `docs/2026-05-31-doc-and-memory-doctrine.md`; `docs/2026-05-28-memory-architecture.md`; `docs/architectural-control-loop.md` (process + verifiability gate); `docs/roadmap/next-next-admiral-captain-hierarchy.md` (per-target ownership, ratified; N5).
- `specs/concepts/{lessons,dreaming,anchor_resolver,target_repo}.md`.
- Code cited by dry-runs: `spawner.rs:993`, `intent_indexer.rs:50-55`, `memory_query.rs:45-52`, `materialization.rs:54`, `anchor_resolver.rs:44`, `config.rs:290` (MeiliConfig), `target_repo.rs:4-7,78`.
