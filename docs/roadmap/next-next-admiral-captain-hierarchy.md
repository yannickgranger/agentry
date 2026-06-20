# 2026-05-24 Roadmap Preview v3 — Self-Extending Fleet (Admiral / Captain Hierarchy)

> **Status: PREVIEW v3 — NOT RATIFIED.**
>
> Successor to `docs/roadmap/current-the-agentry-way.md`. Activates ONLY when activation
> conditions below are met — see `CLAUDE.md ## Active roadmap` for the
> binding pointer.
>
> **v3 amendments (2026-05-25)** layered onto the v2 5-lens council
> deliberation: explicit Admiral / Captain / Officer fleet hierarchy,
> QoS scheduler bridge (B11), per-target-repo doctrine ownership rule,
> dreaming reframe as the engine that fills the QoS-reserved lane, and
> the R0 legacy-rescue cluster (companion doc:
> `docs/roadmap/next-next-legacy-rescue-track.md`).
>
> v2 council material preserved inline with verdicts; where v3 amends
> a v2 verdict, the amendment is noted with rationale.

## Position

At the exit of the current roadmap (`docs/roadmap/current-the-agentry-way.md`), agentry's
defensibility is: **doctrine enforcement (graph-specs equivalence) +
cfdb x-ray + brief-driven Captain+fleet + a self-improvement loop that
amends code via lessons.**

The next phase shifts the differentiator: from *"fleet runs doctrine"*
to **"fleet remembers what broke your build last week and stops your
fleet from writing it again this week."** (Council-ratified pitch
language, v2.)

Human directs (sets goals, ratifies amendments via tiered-trust,
handles must-decide-human escalations); the dreaming crew amends
doctrine, the archivist manages memory tiers, and the human's
intervention surface stays small but load-bearing.

The council surfaced a structural correction: **"audit ≠ approval
gate."** Every state transition writes a signed, immutable record (B8
ledger primitive) BEFORE taking effect in the dispatch path. Approval
gates layer on top as policy, never sit in the path. One design serves
opposite-spectrum buyers (5-person shop and 50k-employee org) with the
same code; policy layers differ.

**v3 sharpens the deployment shape behind that position.** The
operational Captain stops being a workstation-attached Claude session
and becomes a daemon-hosted role-instance. The fleet hosts many such
instances — one per `target_repo` or per engagement — under an
Admiral apex (the operator's workstation session) that routes
critical-problem escalations and authors new role-instances. The shift
is what makes the "fleet that doesn't forget" pitch operationally
honest: forgetting is what happens when the only Captain is the
workstation human's attention, and the fleet has to wait for the human
to wake up.

## v3 amendments overview

| Amendment | What changes | Rationale |
|---|---|---|
| **Fleet hierarchy** (Admiral / Captain / Officer) | Captain stops being session-Claude; becomes daemon-hosted role-instance, N instances per fleet. Admiral = operator's workstation session (apex, critical-problem queue). Officers = sub-fleet under each Captain. | P2 of `docs/roadmap/current-the-agentry-way.md` (#475 in-agentry composer, #612 Commandant + stdin-daemon, #692 ops-dispatcher) already plans the substrate; v3 names the hierarchy and binds it across N0-R0. |
| **B11 — QoS scheduler primitive** | Reserved fleet bandwidth for maintenance lane. Feature work cannot starve self-improvement / target-repo rescue work. | Without QoS, feature urgency consistently beats maintenance importance — the loop runs only when the operator manually pauses feature work. Network-QoS shape: best-effort lane + guaranteed-bandwidth lane. |
| **Per-target-repo doctrine ownership** | `specs/concepts/` is sovereign per `target_repo`. Agentry's `specs/concepts/` covers agentry-self only. Lessons can cross-reference; doctrine does not auto-promote between repos. | Operator-ratified 2026-05-25 ("no cross-project contamination of specs"). Required for multi-Captain fleet — a quirk of qbot-core's domain must not leak into the yg/glean Captain's reasoning. |
| **N0 absorbs Captain** | Captain instance is a contracted officer per `officer.md ## Captain`. No "Captain is special" exemption. Same read/write contract, verdict shape, audit surface as any other officer. | The accountability-protocol substrate is incoherent if one role-type is exempt. Industrial-cto's chain-of-custody argument generalises: vendor SLAs need every role nameable, Captain included. |
| **N1 un-defer reconsidered** | With uniform daemon-hosted roles, "authoring an officer" collapses to writing a role spec + registering a wake-up policy. v2's defer rationale ("no officer scarcity to solve") weakens once Captain-per-target-repo is the norm. | Re-ranked from DEFER to conditional active (gated on R0 demand). Renamed: **N1 — Admiral authors role-instances** (was: Commandant authors officers). |
| **N2 doctrine-amendment scope** | Doctrine amendments land in `target_repo`'s `specs/concepts/`, not agentry's. Cross-repo lesson surfacing exists; cross-repo doctrine propagation does not. | Per-target-repo doctrine ownership rule. Closes the "agentry knows everything about every customer codebase" anti-pattern. |
| **R0 — Legacy rescue cluster** | New cluster, parasitic on N0 / B5 / B8 / N6 / N7 / B11. Two activation modes (continuous QoS-reserved + operator-initiated engagement). Detail in companion doc. | The rescue workflow IS dreaming-in-rescue-mode. v2 framed it as parallel; v3 collapses it into one engine with two activation modes. |
| **Dreaming reframe** | Dreaming is the engine that runs in the QoS-reserved lane. Output is not just lessons — it is *analysis-preparation + dispatch material* the Captain consumes to spawn strategic + opportunistic fixes and tech-debt resorption. EPIC composition in scope. | Operator correction 2026-05-25: dreaming was never scoped as "write lessons nobody reads"; the goal was always to produce dispatch material for Captain. v2 read dreaming too narrowly. |
| **qbot persona stack as reference fleet** | Distinct from R0 rescue mode (see legacy-rescue companion doc § First testbed). qbot's 2026-05-25 persona-stack roadmap (`~/workspaces/qbot-core/docs/roadmap/quant-persona-stack-and-fleet.md`) names *"fleet topology IS the product"* — trading-domain personas (Researcher / Interpreter / RiskOfficer / PMAllocator / etc.) are reference officers under a post-rescue qbot Captain instance. agentry's bridges (B1 / B4 / B5 / B8 / B11 / N7) gate the deployment shape. | Operationalises "fleet topology IS the product" beyond rescue. Without qbot's persona stack as a real deployment, v3's role-runtime claim has no reference fleet outside the rescue workflow. |

## Fleet hierarchy (v3)

```
Operator (human)
  ↕ stdin-daemon  (+ critical-problem escalation surface — the only HITL path)
Admiral   — workstation Claude session; apex; routes critical-problem
              queue; authors new Captain instances; observes fleet trace
              aggregation. NOT a brief author for target repos —
              dispatches by Captain instantiation. Long-running session
              (operator-attended).
  ↕ Captain spawn / despawn  +  inter-Captain trace stream
Captain (one instance per target_repo OR per engagement)
              daemon-hosted role-instance; reads forge issues; runs
              spec-first discovery; authors verbs; dispatches sub-briefs;
              owns engagement lifecycle. Multiple instances coexist as
              peers (yg/agentry-self Captain, yg/qbot-core-rescue Captain,
              yg/glean-bootstrap Captain). Lifecycle is per-instance config
              (short-lived for cron-tick maintenance vs long-running for
              multi-week rescue engagement).
  ↕ Officer dispatch  +  verdict return
Officer  (sub-fleet under one Captain)
              daemon-hosted role-instance; same hosting substrate as
              Captain, different prompt + skill set. Surveyor /
              Diagnostician / Architect / Transformer / Convergence
              (legacy-rescue, see R0), post-mortem-clusterer /
              cfdb-sweeper / graph-specs-checker / split-brain-hunter /
              clean-arch-auditor / fence-proposer (dreaming, existing).
  ↕ Brief dispatch into the coder fleet
Coder fleet  (existing — agentry-self-host-v0 / doc-self-host-v0 / etc.)
```

**Uniformity invariant:** Admiral, Captain, and Officer are all
role-instances on the same hosting substrate (`agentry-role-runtime`).
They differ in **prompt + skill set + wake-up policy**, NOT in
runtime shape. Adding a new officer = writing a role spec + a wake-up
policy entry. There is no per-officer infrastructure.

**Wake-up surfaces** (shared across all role-instances, inherited from
the dreaming spec's existing `Trigger` taxonomy):

- **cron / `routine.tick`** — time-triggered (already wired:
  `routine_tick_scheduler` in `orchestrator-runtime`)
- **routines / event triggers** — `brief.failed`, `gate.violation`,
  `fleet.idle`, future `friction.spike` (already wired:
  `meta_captain_dispatcher` reads `agentry:dreaming:triggers`)
- **stdin-daemon** — human → Admiral routing surface (planned: #612
  "Commandant promotion — persistent Captain + stdin-daemon +
  must-decide-human taxonomy")

**Admiral mode vs Captain mode** (proposed CLAUDE.md amendment, NOT
landed in this PR). Current CLAUDE.md ## Captain mode rule says: "when
the session's primary working directory is
`/var/mnt/workspaces/agentry`, the session is in Captain mode." Under
v3, the operator's workstation session becomes **Admiral mode** —
same directory, same authoring discipline, but the role shifts from
"compose briefs directly" to "spawn Captain instances, route
critical-problem escalations, author role-runtime amendments."
Captain instances run in the daemon, not on the workstation. The
CLAUDE.md edit is a separate brief, not part of this roadmap.

**Disambiguation — MetaCaptain (existing) vs Admiral (new).** The
existing `dreaming.md ## MetaCaptain` is *one Captain instance
specialised for dreaming-trigger dispatch* — not a tier above Captain.
v3 keeps MetaCaptain's existing scope (sessions spawned per trigger,
crew composition routing) and adds Admiral as the operator-facing
apex above all Captain instances (MetaCaptain included).

## Per-target-repo doctrine ownership (v3)

**Rule (operator-ratified 2026-05-25):** each `target_repo` carries its
own `specs/concepts/*.md`, `.cfdb/concepts/*.toml`, and
`.cfdb/queries/*.cypher`. Agentry's `specs/concepts/` is **agentry-self
doctrine only** — orchestratord, brief lifecycle, dreaming, captain
CLI, etc.

**Cross-repo lesson surfacing exists; cross-repo doctrine propagation
does not.** A lesson observed during agentry-self-host work (e.g.
`SplitBrain` flagged by `split-brain-hunter`) lives in agentry's
lesson tier. If the same lesson kind recurs in yg/qbot-core, that's a
separate observation in qbot-core's lesson tier — the Captain on
qbot-core notices the pattern, drafts a doctrine amendment, runs
qbot-core's council, and lands the rule in qbot-core's
`specs/concepts/`. There is no auto-promotion path.

**What stays cross-fleet:**
- Operator's CLAUDE.md (operator-authoring discipline)
- Agentry's CLAUDE.md (Captain doctrine — applies to all Captain
  instances regardless of `target_repo`)
- Skill catalog (`/discover`, `/prescribe`, `/pre-council`, etc.)
- cfdb extractor binaries, graph-specs binary
- Brief composer + verifier substrate

**What is per-target-repo:**
- `specs/concepts/*.md`
- `.cfdb/concepts/*.toml`
- `.cfdb/queries/*.cypher`
- Lesson tier (per-`target_repo` Meilisearch slice)
- Memory tier (per-`target_repo` — re-framed by authority in **N5** (L1–L6); the core/recall/archival temperature axis is L3-continuity eviction only, not the primary axis)
- Council ratification queue
- B8 amendment ledger entries

**Implication for R0 (legacy rescue):** the Transformer officer
produces artifacts in the **customer's** repo, not agentry. The
engagement's exit deliverable is a CI gate the customer's pipeline
runs.

## Council deliberation outcomes (2026-05-24, preserved)

Adversarial council convened to stress-test the v1 preview before
commitment. Five lenses with explicit conflicts of interest: CTO of
agentry (engineering reality), CPMO (product/market), CTO of
50k-employee industrial conglomerate (enterprise procurement), OSS
contributor / hacker (primitives + hackability), startup CTO (cost +
time-to-value).

Five members deliberated through 2-3 rounds of peer DMs. Outputs that
landed unanimously:

- **#968 god-fn splits** = slot 0 / structural ceiling
- **N6 = stream-only, NO DASHBOARD** — surfaces reduced from 5 to 2
- **N0 reframed**: "accountability protocol" (industrial-cto's win)
- **N1 ratification** = structural tiered-trust + kill switch in
  deployment manifest, NOT per-promotion
- **B5 brief-replay** = highest-leverage single item across all lenses
- **B8 amendment ledger** = WRITE-path primitive in 3-layer
  architecture, NOT a stream extension of N6
- Tier-1 (spec) / Tier-2 (impl) taxonomy replaces flat bridge list

Outputs that landed with 4/5: N3 conditional KEEP via B9 + B6
calibration; B6 promoted to bridge slot 2; B8, B9, B10 added.

Outputs that landed with 3/5: **N1 DEFER**. **v3 amends:** with the
uniform-daemon-role insight from the fleet hierarchy, N1's cost model
changes — re-ranking from DEFER to conditional active (gated on R0
demand). See `### N1 — Admiral authors role-instances` below.

## Three coherent strands (council meta-framing, v3 adds Strand 4)

```
Strand 1 — Sequencing (cto-internal)
  N0/N2 flip rationale, B8/B9 bridge additions, scope discipline,
  tier-split activation criterion (specs gate activation,
  impls gate per-cluster shipping)

Strand 2 — Architecture (cpmo)
  N6 read-only stream layer / N7 write control-plane layer /
  B8 write-path primitive underneath both;
  "audit ≠ approval gate" load-bearing distinction;
  pitch language as the product narrative

Strand 3 — Single-product-two-segments (startup-cto + industrial-cto)
  B8 ledger as the one design that serves opposite-end buyers with
  the same code; policy layers (kill-criteria-only for OSS,
  enterprise hooks for regulated) layer on top, never in the path

Strand 4 — Self-improvement loop coherence (v3 addition)
  legacy-rescue + dreaming + QoS are three facets of one machine,
  not three clusters. QoS reserves capacity; dreaming fills it;
  the rescue workflow is the recipe dreaming follows. Without all
  three the loop stalls (QoS alone reserves empty bandwidth;
  dreaming alone produces a backlog the fleet never reaches;
  rescue alone is the operator-poked manual workflow agentry
  exists to mechanise).
```

## SOTA we borrow from (avoid invention)

| Concept | Source | What we take |
|---|---|---|
| Tier model (core / recall / archival) | MemGPT / Letta | Borrowed as the L3-continuity **eviction** mechanism only — **N5** re-frames the primary memory axis as authority (L1–L6), not temperature |
| Sleep-time consolidation | Letta sleep-time agents | Background subagents during fleet idle (the dreaming crew already converged) |
| File-based persistent context | Anthropic memory tool (April 2026) | CLAUDE.md hierarchy (already aligned) |
| Memory verbs as agent tools | AgeMem (2026) | store / retrieve / update / summarize / discard as first-class brief verbs |
| Thread vs identity scoping | LangGraph | per-brief state vs per-`target_repo` identity (v3: per-Captain-instance scoping) |
| Verbal reflection → episodic buffer | Reflexion | lesson generation pattern (already converged) |
| **QoS classes** (v3) | RFC 2475 (DiffServ) | reserved-bandwidth lane for maintenance traffic; best-effort lane for feature traffic |

Anti-pattern (LangMem coupling): memory layer must not be hard-coupled
to orchestration substrate. Tier ownership stays decoupled from
Redis/Meilisearch.

## Three-layer architecture (council-ratified, v3 adds Layer 0)

```
Layer 0 — B11 QoS scheduler primitive (DISPATCH path, v3 NEW)
  Decides which write happens next given lane reservations.
  Dispatcher-level; runs before any state transition reaches B8.

Layer 1 — B8 amendment ledger primitive (WRITE path)
  Every state transition (officer promotion, doctrine amendment,
  memory tier transition) emits a signed, ordered, immutable record
  BEFORE the change takes effect in the dispatch path.

Layer 2 — N6 observability (READ path)
  Derives audit ledger + SIEM forwarder surfaces by tapping the
  B8 stream. Stream + query CLI; no UI in this roadmap.

Layer 3 — N7 enterprise control plane (POLICY hooks)
  Opt-in gates layered ON B8 writes:
   - Enterprise: amendment policy hooks
     (e.g. amendments to scope X require role Y sign-off)
   - OSS default: kill criteria only
  Same codebase, different policy configuration.
```

Load-bearing distinction: **"audit ≠ approval gate."** Approval gates
are policy on top of writes, never in the write path. This is what
makes the same engineering serve opposite-spectrum buyers.

**v3 Layer 0 sits BELOW B8** — B11 picks which dispatch slot serves
the next event given lane reservations, before the write happens. B11
is per-Captain-instance + per-`target_repo`; B8 is per-state-transition.

## Fleet Intelligence Substrate (v3 placement)

> Folded in 2026-05-30 from `docs/roadmap/intelligence-substrate-design.md`.
> The substrate's home is the next roadmap's B6/N2/N5/N6 spine (see
> `docs/roadmap/next-self-extending-fleet.md ## Fleet Intelligence
> Substrate (cross-cluster valuation spine)`); v3 sharpens three placements.

- **N5 (authority model) — it is an L1 derived index.** The substrate's
  `BriefOutcome` corpus + novelty index are re-derivable from `verdicts`
  with no Claude curation — **L1** on the L1-L6 danger gradient (safe; the
  authority lives outside Claude). It is never an L5 digest. This is the
  cleanest doctrinal identity the substrate has, and the substrate was
  designed on the same self-certification principle independently.
- **B11 (QoS, Layer 0) consumes it.** B11-impl already "consumes the B6
  stream as input signal"; the substrate's `rot-velocity` and
  `fleet-regression` terms are that signal — they tell the QoS scheduler
  which maintenance lane to reserve.
- **Strand 4 — it is the measurement facet.** rescue + dreaming + QoS are
  one machine; the substrate is the measurement layer that tells QoS what
  to reserve and dreaming what to work on. Without it the loop reserves and
  fills bandwidth blind.

Scope gate unchanged: gated behind restoring fleet operational health.

## Blockers and bridge taxonomy (v3 — B11 added)

```
STRUCTURAL CEILING — gates EVERYTHING in this roadmap
  └─ #968 split 4 god fns (daemon.rs::run, ::handle_brief, spawner.rs, ...)
     Hot spots #1+#2 in 2025-05-23 roadmap. Council added:
     agentry-role-runtime/ (10,476 LOC) — convergence point preview omitted.

TIER-1 BRIDGES — SPEC, days each, gate roadmap activation
  B1   spec(officers): officer protocol — corps shape, accountability contract
         v3: spec MUST include Captain as a role (no exemption)
  B3   spec(dreaming): doctrine-amendment-proposer crew member
         v3: spec MUST scope amendments per-target_repo
  B4   spec(memory): tiered memory protocol + archivist verbs
         v3: spec MUST scope memory per-target_repo
  B8   spec(ledger): amendment ledger primitive — signed, ordered,
         immutable, written before dispatch-path application
  B9   spec(fence): portfolio-dispatch intake fence (gates N3)
  B11  spec(qos): scheduler reservation primitive — lane definition,
         reservation policy, starvation prevention, observability hooks
         (NEW v3 — extends existing #692 ops-dispatcher primitives:
          idle gate, SETNX lock, three-strikes, autonomous-by-default)

TIER-2 BRIDGES — IMPL, weeks each, gate per-cluster shipping
  B5      feat(observability): brief-replay tool — deterministic
            re-execution from trace + state log. Builds AFTER #968
            stabilizes trace boundaries.
  B6      feat(observability): per-role/per-officer success metrics
            stream (instrument current daemon NOW; stream contract
            outlives refactors)
  B7      feat(test-harness): substrate-agnostic Spawner contract suite
  B8-impl ledger implementation
  B9-impl fence implementation
  B10     feat(operator): kill-switch + freeze + replay-to-alternative-state
  B11-impl qos scheduler implementation — multiplexes wake-up events
            (cron / routine / stdin) to role-instances per lane reservation;
            consumes B6 stream as input signal

CONDITIONAL with N1 (was DEFER in v2)
  B2  promote-officer verb — ships with N1 if R0 demand activates
```

## Priority (v3 — re-ranked)

| Rank | Cluster / Item | Rationale |
|---|---|---|
| **0** | **#968 god-fn splits** | Structural ceiling. Non-negotiable precondition. |
| **1** | **[N2 OR N0 — preserved dissent #1]** | See Preserved Dissents below. v3 unchanged (but N0-first is reinforced by the v3 fleet hierarchy — see dissent #1 note). |
| **2** | **[N0 OR N2 — reverse of 1]** | See Preserved Dissents. |
| **3** | **B5 brief-replay + B8 audit ledger** | Joint pull-forward to current roadmap P3. Resolves operator's #1 unmet pain (B5) + enterprise demo primitive (B8) simultaneously. |
| **4** | **B11 QoS scheduler** (NEW) | Without QoS, dreaming + R0 stall on operator attention. Spec is Tier-1 (days); impl is Tier-2 (weeks). Spec gates activation. |
| **5** | **N6 observability** | Stream-only, 2 surfaces. v3 adds: officer reasoning trace MUST attribute by Captain instance + target_repo. |
| **6** | **N7 enterprise control plane** | Multi-tenant isolation + B10 kill-switch UX. v3 adds: per-`target_repo` policy scoping. |
| **7** | **N5 memory tier** | Archivist as tier manager; hidden-verbs default with opt-in CLI escape. v3: per-`target_repo` scoping. |
| **8** | **R0 legacy rescue** (NEW) | Parasitic on N0 / B5 / B8 / N6 / N7 / B11. Two activation modes. R0a (Surveyor cfdb verbs) ships inside current roadmap as pure cfdb extensions. See companion doc. |
| **9** | **N3 portfolio dispatch** | Tactical-layer only, B9 intake-fence-gated, B6-calibration-gated. v3: portfolio variants share a single QoS budget, not N separate budgets. |
| **10** | **[N4 OR ELIMINATE — preserved dissent #2]** | See Preserved Dissents. |
| **11** | **N1 Admiral authors role-instances** (RE-RANKED — was DEFER) | v3 reconsiders: with uniform daemon-hosted roles, "authoring an officer" = role spec + wake-up policy. Cost model collapses. Conditional on R0 demand. |
| DEFER | **N8 build-provenance / deploy-state telemetry** | Orthogonal to self-evolution loop; post-PMF track. |
| OUT | **Multi-human RBAC, secrets mgmt (Vault/AWS SM), on-prem artifact (k8s/Helm), support SLA, compliance cert path** | Enterprise productization, post-PMF tracks. |

## Preserved dissents

The council did not resolve these. They require operator decision.

### Dissent #1 — N2 vs N0 rank-1

| Lens | Position | Argument |
|---|---|---|
| cpmo, startup-cto, geek-specialist | **N2-first** (demo-grounds) | The doctrine-amendment loop IS the elevator pitch. Everything else is plumbing or vanity. |
| industrial-cto, cto-internal | **N0-first** (technical-grounds) | The amendment-proposer must itself be a contracted officer or the citation chain has no signer. |

**Asymmetry:** N2-first arguments rest on buyer-demo framing. N0-first
argument is a technical claim about signature chain integrity. The
technical claim was not refuted by the N2-first camp during the
council. **Operator decides which weight matters.**

**v3 note:** the fleet hierarchy strengthens the N0-first argument —
if Captain is a contracted officer (per v3 N0 amendment), and the
Captain authors doctrine amendments (per N2), then N0 must land
first or the Captain's amendment signature is unsigned.

### Dissent #2 — N4 final shape

| Lens | Position | Argument |
|---|---|---|
| cpmo, startup-cto (geek leans this) | **ELIMINATE-as-cluster, promote one doctrine line** | Replace N4 entirely with `specs/concepts/` doctrine: "council deliberations must emit traces consumable by B5 replay." Ad-hoc TeamCreate stays. |
| industrial-cto, cto-internal (geek leans this) | **KEEP scope-narrowed** | Mandatory only for state-mutating verdicts (doctrine amendments, officer promotions, contested verdicts). 80% case stays ad-hoc TeamCreate. |

**Asymmetry:** Both formulations close the same audit gap. Difference:
cluster-shape vs doctrine-line shape. Geek's tiebreaker note: "audit
ledger is the load-bearing piece; a one-line rule rots faster than a
topology spec — but cpmo's framing is coherent."

### Dissent #3 — B5 timing (RESOLVED via tier-split)

| Lens | Position | Resolution |
|---|---|---|
| cpmo, startup-cto, industrial-cto | Pull B5 forward to current roadmap P3 | Resolved: B5 spec is Tier-1 (gates activation); B5 impl is Tier-2 (gates per-cluster shipping, after #968 stabilizes). |
| cto-internal, geek-specialist | Tier-2 bridge after #968 (throwaway-anchor concern) | Same resolution. |

## Cluster DAG (v3 — adds B11, R0)

```
#968 (structural ceiling)
   │
   ├──> N0 ─┬──> N4 (if KEPT — scope-narrowed) ─> N3 (officer variant)
   │        ├──> N1 (Admiral authors role-instances; v3 conditional)
   │        └──> (gates N2 per industrial+cto-internal dissent argument)
   │
   ├──> N2 (via B3, per-target_repo scoped)
   │
   ├──> N6 (via B5 + B6)
   │     └──> backs: officer regression suite (N2), variant
   │              comparison harness (N3), audit ledger reads (B8)
   │
   ├──> N5 (via B4 + #474 M5, per-target_repo scoped)
   │
   ├──> N7 (via B8 + B10, per-target_repo policy scoping)
   │     └──> gates enterprise deployment of any state-mutating cluster
   │
   ├──> B11 (NEW — QoS scheduler)
   │     ├──> reserves bandwidth for dreaming, R0, self-improvement
   │     └──> consumes B6 stream as input signal
   │
   └──> R0 (NEW — legacy rescue; companion doc)
         ├──> R0a Surveyor cfdb verbs (early ship into current roadmap)
         └──> R0b-R0e gated on B1 + B11 (Captain-per-engagement)

DEFER: N8 (orthogonal, post-PMF)
```

## Test harness coverage matrix

| Cluster | Test harness requirement | Foundation |
|---|---|---|
| N0 | Officer-contract conformance suite — every officer respects `officer.md` read/write contract + verdict shape; **v3: Captain MUST be in the suite** | new |
| N1 | Role-instance manifest validator + wake-up policy linter | new |
| N2 | Officer regression suite (per-target_repo) | B5 |
| N3 | Variant-comparison harness (deterministic A/B over recorded briefs); B6 calibration evidence | B5 + B6 |
| N4 (if KEPT) | Council deliberation replay + Spawner contract suite | B5 + B7 |
| N5 | Memory regression tests (per-target_repo, consolidation idempotence) + drift-injection chaos tests | B5 + B4 |
| N6 | Cross-brief aggregation property tests; metric-stream contract; **v3: per-Captain/per-target_repo attribution** | B6 |
| N7 | Multi-tenant isolation property tests (brief A cannot read/write brief B); kill switch + replay-to-alt-state operator tests; **v3: per-target_repo policy isolation** | B7 + B10 |
| B11 | Lane-isolation property tests (feature-lane starvation cap); reservation-policy contract tests | B6 |
| R0 | Survey-output ground-truth tests (against qbot-core known-good); Transformer mechanical pass tests | B5 |

## Clusters

### N0 — Accountability protocol (v3: Captain absorbed)

**Goal:** the officer roster is open + every officer is a nameable,
contracted, accountable component — **including the Captain itself**.
`specs/concepts/officer.md` defines durable role identity, substrate
read/write contract, verdict shape, council-summons verb, **and binds
the Captain to the same contract.**

**v3 amendment rationale:** v2 N0 implicitly exempted the Captain
("the operator-facing session, not an officer"). Under the fleet
hierarchy, Captain instances are daemon-hosted role-instances on the
same substrate as any officer — they MUST be specced as such. The
agentry CLAUDE.md ## Captain doctrine continues to apply (operator
authoring rules), but it composes with `officer.md ## Captain` rather
than replacing it.

**Industrial-cto's argument generalizes:** v2 said *"A protocol you
can name in an incident review is the protocol you can put in a
vendor SLA. Without N0, post-incident review answers 'the LLM did
it.'"* v3: this argument fails if the apex authoring role (Captain)
isn't itself nameable. Vendor SLAs assign liability to a named
component; "the Captain" must be that named component.

- **Depends on:** B1
- **Unblocks:** N1, N2, N4, N7
- Tactical vs strategic distinction: tactical officers answer closed
  questions on closed inputs (planner: "what verbs?", reviewer:
  "accept/reject?"). Strategic officers answer open-ended questions
  (strategist: "what should we pursue?"). Both share the protocol;
  verdict shapes differ.
- **Kill criteria:** if `officer.md` requires >3 PR rounds to
  stabilise, pause N0 and run council escalation on the protocol
  itself.

### N1 — Admiral authors role-instances (v3 — REFRAMED from "Commandant authors officers")

**v3 reframe rationale:** v2 deferred N1 on "no officer scarcity to
solve; hype-coded against startup-cto's 'don't pitch agentry that
learns' warning." Under the fleet hierarchy, **scarcity is the
default state** — every new `target_repo` engagement needs a Captain
instance, every Captain needs an officer roster. Authoring a
role-instance collapses to:

1. Role spec (`specs/concepts/officer.md ## <Role>`)
2. Wake-up policy entry (which triggers fire which role)
3. Memory-tier slice provisioning
4. B11 QoS lane assignment

That's a docstring-shaped artifact, not heavy infrastructure. The
"don't pitch agentry that learns" warning still binds — N1's pitch is
*not* "agentry invents its own roles," it's "spawning a Captain on a
new target_repo is one CLI invocation, not a multi-day setup."

**Goal:** the Admiral can spawn a new Captain instance on a new
`target_repo` (or a new engagement on an existing target_repo) by
authoring a role-instance manifest + a wake-up policy. Same for
spawning a new officer under an existing Captain.

- **Depends on:** B1 + B11
- **Unblocks:** R0 multi-engagement, future target_repo bring-up
- **Kill criteria:** if spawning a Captain instance requires >1 PR or
  >1 day of operator work, the abstraction is wrong — pause N1 and
  re-spec the role-instance manifest.

**Counter-position preserved from v2:** cpmo + startup + geek voted
DEFER on the "no scarcity" argument. v3's response is that the
hierarchy makes scarcity the default — but if R0 doesn't activate (no
external engagements), the v2 defer rationale holds. **Conditional
activation:** N1 ships only if R0 ships.

**B2 (promote-officer verb)** un-defers with N1.

### N2 — Doctrine-amendment loop matured (v3: per-target_repo scoped)

**Goal:** lessons mature into doctrine **within the target_repo where
they were observed**. The dreaming crew emits not just code-amendment
briefs (fence-proposer → cypher rule) but also doctrine-amendment
briefs (doctrine-amendment-proposer → `specs/concepts/` or
`CLAUDE.md` edit) **in the target_repo's tree, not agentry's**.
Human ratifies via tiered-trust mechanism; graph-specs equivalence
preserved across edits in each tree.

**v3 amendment rationale:** v2 implicitly assumed agentry's
`specs/concepts/` is the single doctrine corpus. With multi-Captain
fleet on multiple target_repos, doctrine corpora are per-target.
Cross-repo lesson surfacing exists (B6 stream aggregates across
fleet); cross-repo doctrine auto-promotion does not.

- **Depends on:** B3 + B5 + B6 + B8 + B9 (+ N0 per dissent #1
  argument; cpmo+startup+geek dispute the N0 dependency)
- **Evidence-trail requirement:** a doctrine amendment proposal must
  cite the lessons that motivated it (≥N occurrences of same
  `LessonKind`), the bounded context it belongs to, the spec-grep
  that confirms no existing pillar covers the gap, AND (per N0
  reframe) the contracted Captain instance that authored the
  proposal. **v3 adds:** amendment scope MUST be the target_repo
  whose lessons motivated it.
- **Critical test surface:** officer regression suite (B5) — when
  doctrine changes evolve officer prompts, does verdict quality hold
  across past briefs **in the same target_repo**?
- **Kill criteria:** if officer regression rate >5% per amendment
  cycle, pause doctrine amendment in that target_repo only.

### N3 — Portfolio dispatch (intake-fenced, tactical only)

**Goal:** under irreducible uncertainty, dispatch N variants of the
same brief in parallel and select by measurable signal. **Tactical
layer only in this roadmap.**

- **Depends on:** B6 calibration evidence + B9 intake fence
- **Hard intake invariant (B9):** brief intake REJECTS N-variant
  dispatch unless three required fields present:
  1. `RetirementCriterion` — named B6 stream + threshold value + window
  2. Per-brief token budget declaration
  3. Selection metric reference
- **Layering:** tactical layer ONLY (10 planner prompts on the same
  brief, CI gates the loser). Officer-portfolio + doctrine-portfolio
  variants DEFER to successor roadmap.
- **v3 amendment:** portfolio variants share a single QoS budget on
  B11, not N separate budgets. The "try 10 implementations for $5"
  pitch holds, but the reservation is one budget allocated across N
  variants.
- **Pitch:** "agentry can do what humans can't — try 10
  implementations of the same brief in parallel for $5, keep the one
  that passes CI, kill the other 9 in 4 minutes."

### N4 — Council mechanism (PRESERVED DISSENT — see Dissent #2)

**Option A (cpmo + startup):** ELIMINATE as cluster; promote one
doctrine line in `specs/concepts/`: *"council deliberations must emit
traces consumable by B5 replay."* Ad-hoc TeamCreate stays.

**Option B (industrial + cto-internal):** KEEP at rank 8 (now rank 10),
scope-narrowed to MANDATORY only for state-mutating verdicts
(doctrine amendments, officer promotions, contested verdicts). 80%
case stays ad-hoc TeamCreate.

Operator decides.

### N5 — Memory tier maturation (v3: per-target_repo scoped)

> **Note:** This section was re-specced by authority (not temperature)
> per #1338, sourced from `docs/2026-05-28-memory-architecture.md`
> (DRAFT — not ratified). The authority-based model is the current
> working design; it remains subject to council ratification and a
> `specs/concepts/` PR before it binds brief dispatch or code.

**Goal:** per-`target_repo` memory organised by authority (source-of-truth
× visibility), not by temperature. Sleep-time roles re-derive from
authoritative sources on demand; nothing accumulates as Claude-curated
opinion.

**Primary axis — authority, not temperature.** The original
core/recall/archival (hot/warm/cold) framing is an access-pattern
optimisation masquerading as an architecture. Temperature decides
eviction; authority decides safety. A cold fact is still safe; a hot
opinion is still a disaster. The authority cut makes the dangerous
memory visible; the temperature cut hides it inside "hot" where it does
the most harm. (Source: `docs/2026-05-28-memory-architecture.md
## Position` and `## Invalidation physics differ per memory type`.)

**Six layers by authority** (source: memory-architecture.md `## Six layers by authority`):

| Layer | Source of truth | Claude the authoritative filter? | agentry example |
|---|---|---|---|
| **L1 Derived index** | code / git / forge / verdicts | No | cfdb; intents index; lessons index |
| **L2 Reviewed artifact** | artifact, gated by review + graph-specs | No | `.agentry/lessons.md`; `specs/concepts/`; `CLAUDE.md`; RFCs |
| **L3 Continuity snapshot** | timestamped snapshot of state-at-T | partial | `mcp__memory__save_state`; session states; git-resume startup hook |
| **L4 Preference / directive** | the user | partial | `feedback_*.md` memories; `CLAUDE.md` user rules |
| **L5 Strategic rationale / digest** | a lossy capture of past reasoning | **Yes — danger zone** | the #611 archivist as originally designed |
| **L6 Opinion / assumption** | none | **Yes** | banned (`CLAUDE.md` "what not to save") |

The table sorts top-to-bottom from "Claude is not the filter" to
"Claude is the only filter" — that gradient is the danger gradient.
L1 and L2 are safe because authority lives outside Claude. L6 is banned.
L5 is the case the fleet is building; its resolution is below.

**L5 resolution — convert to L1, never store.** The #611 archivist as
specced (session-digest index) is L5: authoritative (no external source
to re-check the digest against), opaque (Claude curates the digest),
and opinion-shaped (a summary of reasoning). The resolution is NOT to
add review or scoring on top of the digest. It is to convert L5 into L1:
never store a Claude-curated digest at all. Re-derive rationale on demand
from reviewed artifacts — forge issue threads, RFC bodies, and git log —
via a role. A role that re-reads those on demand gives L1 safety
(re-derivable, source-backed) instead of L5 danger (authoritative,
opaque, opinion-shaped). **There is no L5 store. L5 is a query against
L1+L2 sources.** (Source: memory-architecture.md `## The L5 resolution`.)

**Three roles realise L1 re-derivation** (source: memory-architecture.md
`## Roles are the L1 operational mechanism`):

- **Backlog archaeologist** — re-derives INTENT from the forge backlog
  (forge → INTENT). What did we mean to build?
- **Git crawler** — re-derives HISTORY from git commits, PRs, and commit
  messages (git → HISTORY). What actually happened, in what order?
- **Doctrine archivist** — re-derives the canonical CONCEPT from
  `specs/concepts/` and the RFCs (specs + RFCs → CONCEPT). What is the
  ratified meaning of a term, right now?

**Homonym — two "archivists", opposite safety.** The doctrine archivist
above is NOT the forge issue #611 "archivist". Same word, opposite
positions on the danger gradient: the #611 archivist *stores*
session-digests (L5: authoritative, opaque, opinion-shaped); the
doctrine archivist *re-derives* canonical concepts from the spec corpus
(L1: source-backed, re-derivable, fact-shaped). Any spec or brief using
the word "archivist" MUST disambiguate which one it means. (Source:
memory-architecture.md `## Roles are the L1 operational mechanism
### HOMONYM FLAG`.)

**Temperature applies to eviction of continuity (L3) only.** For L3
continuity snapshots, recency governs invalidation and the existing
core/recall/archival vocabulary may be reused as an access-pattern
optimisation. For facts (L1/L2), the invalidation signal is source-change,
not age. For methodology, the invalidation signal is a better-scored
method for the same problem-class, not recency. Applying temperature to
L1 or methodology is the wrong signal. (Source: memory-architecture.md
`## Invalidation physics differ per memory type`.)

**v3 amendment preserved:** the layer model is per-`target_repo`.
Agentry's L1/L2 slice covers agentry-self; qbot-core's slice covers
qbot-core; they do not share storage or curation policy. Roles
(backlog archaeologist, git crawler, doctrine archivist) are per-Captain
(one instance per Captain under the officer roster).

- **Depends on:** B4 + #474 M5 + B5
- **Surface discipline:** roles run on fleet-idle ticks with sane
  defaults invisible to the operator; raw verbs (re-derive / re-index /
  invalidate) exposed as opt-in CLI escape hatches, NOT primary surface.
- **Critical test surface:** re-derivation idempotence + drift-injection
  chaos tests (same role, re-run, same result).
- **Kill criteria:** if doctrine archivist re-derivation produces a
  concept summary that diverges from `specs/concepts/` on three
  consecutive runs, freeze auto-derivation and require human
  ratification per run.

**Substrate tie-in.** The Fleet Intelligence Substrate's cross-brief
corpus + novelty index are an **L1 derived index over `verdicts`** in this
model — see ## Fleet Intelligence Substrate (v3 placement).

### N6 — Observability (stream-only, 2 surfaces; v3: per-Captain attribution)

**Goal:** cross-cutting observability competitors structurally cannot
build. **DESCOPED from 5 surfaces to 2 by council convergence.**
Stream + query CLI; **NO dashboard work in this roadmap.**

**Surfaces shipped:**

1. **Officer reasoning trace** (primary) — parasitic on N0 alone,
   earliest landing, doubles as audit surface for the B8 ledger.
   **v3: attribution MUST include Captain instance, target_repo,
   officer instance.**
2. **Cross-brief aggregation** (secondary) — late-tail, requires
   N2+N5 to have produced evolved doctrine to aggregate over. **v3:
   aggregation within a target_repo by default; cross-target_repo
   aggregation is an explicit operator query.**

**Surfaces deferred to successor roadmap:**
- Drift accumulation dashboard
- Memory tier inspector
- Council deliberation trace

**Critical architectural point (cpmo + industrial):** N6 is the
READ-path layer that taps the B8 ledger stream. Audit-ledger surface
and SIEM forwarder surface are extensions DERIVED from B8 by tapping
the stream — same engineering, correctly attributed.

**Implementation note (geek + cto-internal):** the existing
`orchestrator-dashboard/src/routes/views.rs` (1403 LOC) is the
EXTENSION target — N6 ships as stream + CLI + extensions to existing
surface, NOT net-new dashboard infrastructure.

### N7 — Enterprise control plane (v3: per-target_repo policy scope)

**Goal:** opt-in policy hooks layered on B8 writes. Closes
"self-modifying without governance" objection without throttling
autonomy.

**Scope (council-ratified):**
- Multi-tenant isolation (proof brief A cannot read/write brief B's
  state; asserted by B7 spawner contract extension)
- Kill switch UX (built on B10 primitives: freeze +
  replay-to-alternative-state)

**v3 amendment:** policy hooks on B8 writes are scoped to a
`target_repo`. Different target_repos may carry different policy
configurations (yg/qbot-core with strict destructive-verb gates;
yg/agentry-self with looser autonomous mode). The hook substrate is
shared; the policy configuration is per-repo.

**REMOVED from scope (cto-internal scope-discipline argument,
industrial conceded):**
- Multi-human RBAC, OIDC/SAML integration, group→role mapping —
  deferred to post-PMF enterprise track

**Three-layer architecture role (recap):** N7 is Layer 3 (POLICY
hooks) on top of B8 (Layer 1 write-path) and N6 (Layer 2 read-path);
v3 adds B11 as Layer 0 (DISPATCH path) underneath.

- **Depends on:** B8 + B10 + B7
- **Test harness:** multi-tenant isolation property tests; operator
  command tests for kill switch + replay-to-alt-state; per-target_repo
  policy isolation tests (v3).

### N1 — Commandant authors officers (v3: SUPERSEDED by N1 above)

v2's N1 framing is superseded by the v3 reframe above (Admiral
authors role-instances). Section preserved here as a historical
pointer only.

### N8 — Build-provenance / deploy-state telemetry (DEFER, unchanged)

**Gap surfaced by cto-internal after operator-pain data:**
`feedback_runner_binary_install_required.md` documents that cargo
build leaves OLD code in containers; operator has zero signal whether
today's deploy is the code running in tonight's brief.

**Orthogonal to N0-R0 self-evolution loop.** Different concern,
different substrate. DEFER to next-next roadmap or productization
track.

### B11 — QoS scheduler (NEW, v3)

**Goal:** dispatcher-level reservation of fleet capacity for
maintenance traffic, ensuring feature work cannot starve
self-improvement / target-repo rescue work.

**Network-QoS shape:**
- **Best-effort lane** — feature briefs (operator-initiated, urgent,
  competes for whatever capacity is available)
- **Reserved maintenance lane** — dreaming-crew briefs, R0 rescue
  briefs, agentry-self-improvement briefs. N% of capacity guaranteed
  regardless of feature queue depth.

**Capacity dimensions** (lane reservation applies independently to
each):
- Brief queue slots
- LLM token budget (per provider per month)
- Coder-fleet container concurrency
- Captain-cycle attention (per Captain instance, how many wake-up
  events are reserved for maintenance vs feature)

**Substrate primitives already in place** (extend, don't reinvent):
- `OpsDispatcher` (#692) — fleet.idle → crew dispatch, SETNX lock,
  three-strikes, idle-gate. The "opportunistic" version of QoS.
- `meta_captain_dispatcher` — trigger routing
- `agentry:dreaming:triggers` stream — closed Trigger taxonomy

**What B11 adds beyond #692:**
1. **Guaranteed lane** (not just opportunistic on fleet.idle) — the
   reserved lane fires even when the fleet is busy with feature work,
   preempting at slot/token/concurrency level.
2. **Per-target_repo lane partitioning** — qbot-core's reserved
   maintenance bandwidth is independent of agentry-self's.
3. **B6 calibration loop** — reservation thresholds adjust based on
   B6 stream (if maintenance lane consistently underutilised, shrink;
   if backlog growing, grow).
4. **Observability surface** — N6 stream emits lane-utilisation
   metrics per Captain per target_repo per lane.

**Depends on:** B6 (input signal), #692 (substrate primitives)
**Unblocks:** R0 continuous mode, agentry self-improvement continuous
mode, N2 doctrine-amendment loop running unattended

**Kill criteria:** if reserved lane causes >10% feature-queue
starvation (measured: feature briefs waiting >P95 dispatch latency),
pause B11 and re-spec the lane policy.

### R0 — Legacy rescue (NEW cluster, v3)

**See companion document:**
`docs/roadmap/next-next-legacy-rescue-track.md`

**Summary:** rescue an under-spec'd legacy codebase by running the
dreaming engine in rescue-mode against it. Output: enforcement
substrate (`specs/concepts/*.md` + `.cfdb/queries/*.cypher`) in the
**target's** repo, deployed CI gate, B8 amendment ledger of the
engagement.

**Two activation modes:**
1. **Continuous** — QoS-reserved maintenance lane on a
   Captain-instance bound to a target_repo runs the rescue workflow
   steady-state, catching drift before it accumulates.
2. **One-shot** — operator-initiated engagement spawns a dedicated
   Captain instance for the engagement lifecycle (weeks-to-months),
   walks the 9-step workflow on the legacy codebase, retires when
   engagement exits.

**Sub-clusters:**
- R0a — Surveyor cfdb verbs (3 verbs + 2 enrichment passes; ships
  inside current roadmap)
- R0b — Surveyor officer spec
- R0c — Transformer skill (`/rfc-to-artifacts`)
- R0d — Diagnostician + Architect officers
- R0e — Convergence officer formalisation

**Depends on:** N0 (officer protocol), B11 (continuous mode),
B5 + B8 (deliverable surfaces), N6 (engagement-progress observability),
N7 (destructive-verb policy gates)

**Kill criteria:** R0a verbs produce noise on qbot-core (first
testbed) → halt before R0c; R0c Transformer transform is interpretive
in practice on RFC v4 → re-spec the skill scope before continuing.

## qbot persona stack as reference fleet — post-rescue (v3 NEW)

**Distinct from R0 rescue mode.** qbot-core's R0 role (testbed for the
rescue workflow, dreaming-in-rescue-mode) is fully specified in
`docs/roadmap/next-next-legacy-rescue-track.md` § First testbed —
qbot-core. This section covers qbot's **second-order role**: hosting
the trading-domain persona stack as the reference deployment for the
role-runtime substrate after rescue completes.

**Source.** `~/workspaces/qbot-core/docs/roadmap/quant-persona-stack-and-fleet.md`
(drafted 2026-05-25, PREVIEW, not ratified). Trigger: Man AHL /
Anthropic talk on systematic-trading skills governance. The doc names
*"agentry as productized qbot; fleet topology IS the product"* —
making that claim operationally true is what agentry's bridge
maturation unblocks.

**Persona-to-primitive mapping** (qbot's 8 missing trading-domain
personas → agentry role primitives; no new infrastructure crates on
either side):

| qbot fleet element | agentry primitive | Ships under |
|---|---|---|
| `Captain.qbot-core-persona-stack` (separate from rescue Captain) | daemon-hosted role-instance on `agentry-role-runtime` | v3 fleet hierarchy + N1 |
| Researcher / DataScientist / Interpreter / PeerReviewer / RiskOfficer | role-instances under qbot Captain (prompt + tool allowlist + wake-up policy) | v3 N0 + N1 |
| News/Macro poller | role-instance with `routine.tick` wake-up | already wired |
| Backtest engine (compute heavy) | coder fleet container executing `BACKTEST` verb via `series-cli` | already wired |
| `.research/<id>/` handoffs | `RedisHandoffStore` (#228) + B4 tiered memory (per-target_repo) | #228 ships; B4 spec is Tier-1 |
| Parallel hypotheses (8 = 8 containers) | coder fleet pool + parallel brief dispatch | already wired |
| Resource specialization (long-think vs compute vs poll) | **B11 QoS lanes** per capacity dimension | v3 Tier-1 spec |
| PMAllocator capital-write authority | **N7 destructive-verb policy hooks** on B8 writes | v3 |

**Substrate extensions** (extensions, not new substrate):

- Brief verb taxonomy: research verbs (`HYPOTHESIZE` / `SOURCE-DATA` /
  `BACKTEST` / `INTERPRET` / `PEER-REVIEW` / `RISK-ASSESS` / `ALLOCATE`
  / `MONITOR`) anchor on `.research/<id>/<artifact>`. Same
  anchor-validation gate as code verbs.
- cfdb sub-keyspace `qbot-research` indexes research artifacts
  (hypothesis-id, falsifiability claim, OOS partition, regime
  coverage, decay window). Same extractor binary; new node types
  declared per per-target_repo `.cfdb/concepts/*.toml`.
- graph-specs corpus extension: research-spec ↔ research-artifact
  equivalence (e.g. "hypothesis.md MUST cite falsifiability +
  OOS-partition + timestamp+commit pinning"). Same `graph-specs check`
  binary; new corpus tree in qbot.
- Trigger taxonomy extension: `research.hypothesis.proposed`,
  `research.results.arrived`, `research.peer.passed`,
  `research.risk.approved` — closed-enum addition to
  `dreaming.md ## Trigger`.

**Agentry-as-unblocker.** qbot's persona stack is downstream of
specific agentry bridges:

| Bridge | Unblocks (qbot side) |
|---|---|
| B1 — `officer.md` (Tier-1) | Persona-as-contracted-officer status; replaces ad-hoc `subagent_type` definition |
| B4 — tiered memory (Tier-1 spec) | `.research/<id>/` retention + promotion + archival (qbot doc §9 Q2/Q3 — failed-hypothesis preservation) |
| B5 — brief-replay (Tier-2 impl) | Research reproducibility (qbot doc §9 Q5 — frozen-snapshot replay; Gate OOS honesty depends on this) |
| B8 — amendment ledger (Tier-1 spec) | RiskOfficer veto + PMAllocator decision audit trail — signed-ordered-immutable record before dispatch-path application |
| B11 — QoS scheduler (Tier-1 spec) | Long-think Researcher vs compute Backtester vs cheap News-poller lane separation at production volume |
| N7 — destructive-verb policy | PMAllocator capital-write authority — requires policy hooks gating live-account writes |

**Beyond the bridges — generic role-runner (#1092).** The bridge
maturation above is necessary but not sufficient. Today's
`crates/agentry-role-runtime/src/bin/` ships one runner binary per
role family (`coder-claude-runner`, `reviewer-claude-runner`,
`shipper-runner`, etc.); each role JSON's `entrypoint_script` invokes
a specific binary. A non-coder persona requires either a new
per-family runner binary or — cleaner — a generic role-runner that
consumes the role JSON's `system_prompt` + `allowed_tools` +
`mcp_servers` directly. Filed as #1092; lands under the current
roadmap as `agentry-role-runtime` feature work, NOT a v3-activation
dependency. The FSM side is already generic: #758 / #773 de-gated the
historical `role_kind` allowlist and the translator now emits a
generic `RoleDone` for any role outside the `coder` / `ci-watcher`
special cases (`lifecycle_ports.rs:335-346`). Distinct from B1's
"persona-as-contracted-officer status" — B1 specs the contract; the
runner-runtime executes against it.

Until these land, qbot's persona stack is constrained to ad-hoc
`subagent_type` definitions on Claude-Code-as-substrate. After they
land, the same prompts run as contracted officers on
`agentry-role-runtime`, observed via N6, gated by N7. Same prompts,
qualitatively different deployment.

**Sequencing relative to R0.** Persona-stack work begins **after**
qbot's §−1 resorbing loop drains (qbot's CLAUDE.md priority gate) AND
R0 has produced enforcement substrate in qbot's tree. The PoC slice is
*one* persona end-to-end (qbot doc §7 step "containerize one persona
end-to-end (researcher most likely)"). That slice doubles as the
agentry-side proof that the role-runtime substrate hosts non-coder
roles, gated by the same `graph-specs check` engine as code roles.

**Operator decisions surfaced (not resolved here):**

1. **Captain-instance topology on qbot-core.** Two Captains
   (`Captain.qbot-core-rescue` per legacy-rescue companion doc §
   Suggested qbot-core engagement shape, plus
   `Captain.qbot-core-persona-stack` for trading-domain personas) vs
   one Captain handling both with mode-switching. v3 hierarchy
   supports either ("one instance per `target_repo` OR per
   engagement").
2. **Persona-prompt ownership location** (qbot doc §9 Q1). Per
   per-target_repo doctrine: qbot's `specs/concepts/`. This v3
   amendment closes that open question — recorded here as the
   doctrine pointer.

## Minimum-viable reduction (v3 — adjusted)

Alternative if operator wants a defensible slice without committing to
the full roadmap shape:

> **Ship only: B6 + B5 + B11 + tactical-N3 (with B9 fence) + N6-as-stream-CLI + R0a.**
>
> v2 was: B6 + B5 + tactical-N3 + N6-as-stream-CLI.
> v3 adds B11 + R0a. B11 because without it the loop stalls on
> operator attention; R0a because Surveyor verbs are pure cfdb
> extensions deliverable inside the current roadmap.

The minimum-viable shape demonstrates the self-extending loop
end-to-end: B11 reserves capacity, dreaming + R0a Surveyor fill it,
B5 + B6 + N6 observe it. Without B11, the demo requires operator
intervention to trigger the loop.

Minority position (1/5) from v2 council but preserved — the
radical-parsimony alternative if the operator wants ship-first /
commit-later sequencing.

## Pitch language (council-ratified, adopt verbatim)

> **"agentry remembers what broke your build last week and stops
> your fleet from writing it again this week."**

Meta-positioning:
> *"Don't pitch 'agentry that learns' — pitch 'agentry that doesn't
> forget.'"*

**v3 retrospective-mirror pitch** (sourced from R0 companion doc):
> *"You have 200,000 lines of code your team's been afraid to touch
> for two years. We give you back a codebase with a CI gate that
> blocks the next person from making it worse."*

**B8 vs N7 disambiguation:**
- B8 answers the auditor question ("show me what your fleet did")
- N7 answers the CISO question ("show me how I stop / scope / restrict
  it")
- Both required for enterprise deployment of any state-mutating
  cluster.

**4-minute demo arc:**

1. Run brief, CI fails (familiar pain — every dev has lived this)
2. Lesson generated, doctrine amendment proposed, ratified via
   tiered-trust
3. Run adjacent brief that would have triggered the same failure.
   Fleet refuses BEFORE the build runs.
4. Pull up B5 replay: here's the original failure, here's the rule
   that landed, here's the proof it would re-fail without the rule.

N2 is the loop. B5 is the receipt. N6 cross-brief aggregation is the
secondary surface ("you've prevented 14 recurrences of 6 distinct
failure classes this week").

**v3 secondary demo arc — multi-Captain fleet:**

1. Admiral (operator's session) spawns a Captain on yg/qbot-core
   with rescue intent. One CLI invocation; Captain is daemon-hosted.
2. Captain runs Surveyor → produces friction map of qbot-core's 74
   crates. Friction zones in qbot-core's lesson tier, NOT agentry's.
3. Concurrently: B11-reserved maintenance lane on agentry-self
   Captain runs cfdb-sweeper on agentry. agentry's drift lessons
   accumulate in agentry's lesson tier.
4. Two Captains run in parallel. Per-target_repo doctrine prevents
   cross-contamination. Admiral observes both via N6 stream.

## Activation criterion (tier-split — resolves activation-hostage problem)

V1 had a single criterion: "B1-B7 land before next roadmap activates."
Council ruled this dishonest about scope and hostage-taking for months
while competitors keep shipping.

**V2 tier-split activation criterion (v3 amends Tier-1):**

1. P0-P4 of `docs/roadmap/current-the-agentry-way.md` drain per its retirement criterion
2. **Tier-1 bridge SPECS land** (days each): B1, B3, B4, B8 spec, B9
   spec, **B11 spec** (v3 addition)
3. #968 god-fn splits land (or visible meaningful progress)
4. Operator edits `CLAUDE.md ## Active roadmap` to point here

**Per-cluster shipping criterion** (separate from activation):

- N0 ships when B1 spec + B7 contract suite impl land
- N1 ships when B1 + B11 impl land **AND R0 demand exists**
- N2 ships when B3 impl + B5 impl land (per-target_repo)
- N3 ships when B6 impl + B6 calibration evidence + B9 impl land
- N5 ships when B4 impl + #474 M5 + B5 impl land (per-target_repo)
- N6 ships when B5 impl + B6 impl land
- N7 ships when B8 impl + B10 impl + B7 impl land
- B11 ships when B6 impl lands + reservation policy spec ratified
- R0a ships inside current roadmap (no dependencies on this roadmap's
  activation)
- R0b-R0e ship when B1 + B11 + first testbed (qbot-core) survey
  produces signal

This unblocks the new roadmap to activate in weeks (spec velocity)
instead of months (impl velocity), while preserving the dependency
discipline at the cluster level.

## Retirement criterion

Active clusters (N0, N2, N3, N4-if-kept, N5, N6, N7, B11, R0) drained.
N1 conditional on R0 demand. N8 stays deferred unless trigger
conditions fire. On exit, operator edits `CLAUDE.md ## Active roadmap`
to point at the next roadmap or marks it dormant.

## Deferred items (explicit list, v3-amended)

| Item | Reason | Re-evaluation trigger |
|---|---|---|
| **N1 Admiral authors role-instances** | Conditional on R0 demand (v3 reconsiders v2's flat DEFER) | R0 ships with first external engagement |
| **N8 build-provenance / deploy-state telemetry** | Orthogonal to self-evolution loop | Productization track |
| **N3 officer-portfolio + doctrine-portfolio variants** | Soft-deps + research-shaped | Successor roadmap |
| **N6 surfaces 3-5** (drift dashboard, memory tier inspector, council deliberation trace) | Behind substrates that don't exist yet | Successor roadmap |
| **Multi-human RBAC + OIDC/SAML** | Enterprise scope creep beyond HITL discipline | Post-PMF enterprise track |
| **Secrets management (Vault/AWS SM/Azure KV)** | Enterprise-deployment-substrate | Post-PMF enterprise track |
| **On-prem artifact (k8s/Helm/air-gapped)** | Enterprise-deployment-substrate | Post-PMF enterprise track |
| **Support SLA + procurement surface** | Out of roadmap scope | Post-PMF productization |
| **Compliance certifications (SOC2/ISO27001)** | Architectural prerequisite ships in B8; cert itself is separate workstream | Post-PMF enterprise track |
| **N6 dashboard UI** | Stream-only this roadmap; UI is productization parity | Successor productization track |
| **CLAUDE.md ## Admiral mode amendment** | Doctrine edit, separate brief from roadmap | Workstation Claude shifts from Captain mode to Admiral mode behaviorally |

## DRAFT — Memory retrieval borrow (post-Alake review, 2026-06-06)

> **Status: DRAFT — NOT RATIFIED.** Captain-authored from an operator +
> Captain review session (2026-06-06) comparing agentry's memory model
> against Richmond Alake's `memorizz` library and his MongoDB "memory
> provider" talk. It ranks **below the v3 Priority ranks 0–11**
> (## Priority (v3 — re-ranked)) and refines **N5** (memory tier) + bridge
> **B4** (tiered memory protocol); it adds no new cluster. Promotion of any
> item into `specs/concepts/` requires a council + spec PR per
> `CLAUDE.md ## Spec-first discipline`. Gated behind the active roadmap's
> P0–P4 drain AND N5 activation — "when we get there" work, not active drain.

### Framing — what is borrowable, and the filter

`memorizz` is **not an architecture to adopt** — its first principles are
the inverse of agentry's (accumulate vs re-derive; personalize vs
idempotent; the store *is* truth vs source *is* truth — ## Position and the
authority model in `docs/2026-05-28-memory-architecture.md`). It is a
**vendor pattern-showcase** for "MongoDB + Voyage AI as *the* memory
provider." What crosses into agentry is a **menu of retrieval / indexing
mechanisms**, filtered by one test the authority model already implies:

- **Index-shaped** — the source stays authoritative, the index is a
  rebuildable cache → **L1-safe, borrow.**
- **Store-shaped** — the store *is* the truth and it accumulates →
  re-introduces the authoritative + opaque + opinion shape → **decline.**

Every borrow below is index-shaped, so none touches the authority axis. The
net is **one capability agentry genuinely lacks — semantic / hybrid
retrieval — plus its enablers.** agentry's current recall is lexical
token-match by *index choice, not by doctrine*
(`specs/concepts/lessons.md ## LessonStore`, `relevant_for`); upgrading it
is pure upside with zero authority-model conflict.

### Ranked borrow (refines N5 / B4 — ordered below v3 rank 11)

| # | Borrow | L1-safety basis | agentry home | Note |
|---|---|---|---|---|
| 1 | **Hybrid (vector + lexical) retrieval** over the intents / lessons indexes | embedding is a derived index over verdicts / lessons; source stays truth | `LessonStore::relevant_for` + `IntentIndexer` search (today: shared lexical token-match) | Highest value — closes the one concrete retrieval gap. Meilisearch already supports hybrid search → no new datastore. |
| 2 | **Chunked ingestion + recall** as a role's fetch layer | re-derives from reviewed artifacts (specs / RFCs / issues) on demand | the unbuilt **doctrine-archivist L1 role** (`2026-05-28-memory-architecture.md ## Roles are the L1 operational mechanism`) | Concrete mechanism for "re-derive canonical CONCEPT on demand." Gated on that role existing. |
| 3 | **Voyage AI embeddings + rerankers** as the retrieval *model* | API artifacts, separable from MongoDB Atlas; sit behind a port | enabler for #1 and #2 | Model choice (consistent with "non-Claude APIs are fine" — embeddings are not reasoning), not a substrate commitment. The reranker lifts hybrid precision. |
| 4 | **Toolbox / dynamic tool retrieval** — store tool schemas, retrieve the relevant subset pre-LLM | schemas derive from the role registry | `specs/concepts/tool_pack.md` / `allowed_tools.md` | Activate ONLY if a role's tool surface outgrows a static pack. Current narrow roles do not need it — shelf item. |
| 5 | **Memory signals** (recall-recency, recall-count) as ranking inputs | sort signals over a derived index | intents / lessons ordering (today: `discovered_at` only) | Minor recall-quality enrichment. |

### Retrieval timing — speculative pre-fetch (enriches #1)

Borrow #1 upgrades *how* recall ranks (semantic over lexical); this enriches
*when* it fires and *what it keys on*. Hermes' gateway queries its
external-memory provider **speculatively after the first turn**, against the
conversation's *direction* — anticipating the next question, not the literal
current one (Hermes architecture overview, Alejandro AO / Hugging Face,
2026-06). agentry analogue, folded into the #2048 retrieval contract when
specced: `captain ground` (and the composer role #475) should pre-fetch
lessons / intents against the **brief's emerging shape** — the
`specs/concepts/` section it cites, the bounded context it touches, the
read-surface files — not only the literal verb keywords handed to
`LessonStore::relevant_for`. The "need" a prior must associate to is usually
clearer from where the work is heading than from the words already typed;
keying recall on shape surfaces the conceptually-relevant-but-differently-worded
lesson that a lexical match drops. L1-safe — read-only, index-shaped, no
authority-axis impact (the *trigger* changes, the source stays truth).
Complementary to borrow #5: shape is a retrieval *key*; recall-recency / count
are ranking inputs over the result set.

### Validated by the comparison — already built, do not change

- **Workflow memory** (store failures, recall to avoid re-walking) is
  agentry's lessons + dreaming loop, built *stricter* (cross-brief
  threshold + `LessonCouncil` ratification + `fence-proposer` graduation —
  `specs/concepts/{lessons,dreaming}.md`). Alake stores raw single
  failures; that is the *BAD lesson* shape agentry already names
  (`2026-05-28-memory-architecture.md ## Methodology is the apex memory value`).
- **Persona** decomposes into lens (L2 role / council config — already
  present), user-model (L4 `feedback_*.md`, kept *user-authored*, not
  agent-inferred), and evolving-self (routed to the scored methodology
  tier, P7). No accumulation needed; for the roles that matter, persona
  drift would *break* the determinism the model prizes.

### Declined — with the specific reason

- **Accumulating episodic / conversation store** — re-adds the
  authoritative + opaque shape; agentry already has the *derived*
  equivalent (trace stream + `intents` index).
- **Persona drift** — breaks "same (method + facts) → same reasoning," and
  a code fleet has no end-customer to build a relationship with.
- **Semantic caching** — approximate similarity match returns a *different
  question's* answer; breaks determinism. Exact-key caching only.
- **The `memorizz` Python framework itself** — a Python + Mongo service in
  the loop *is* the LangMem coupling anti-pattern (## SOTA we borrow from):
  memory hard-coupled to the orchestration substrate.

### Deferred — a real substrate decision, made when the subsystem exists

- **MongoDB for the methodology tier (P7).** The authority model is
  **silent on DB choice** — it constrains *what* is stored and *how it is
  invalidated*, not the engine. A method record is a nested `(problem-class
  + procedure + scored-outcome-history)` document, problem-classes form a
  graph, and recall wants vectors — document-flexibility + graph + vector in
  one engine is MongoDB's sweet spot and an awkward Meilisearch + cfdb
  stitch. Evaluate Mongo vs the stitch *when P7's methodology library is
  specced*, on capability-vs-overlap — not now. Declined for the *current*
  search surface only (Meilisearch already covers it → Mongo there is
  overlap with no capability gain).

### Sources (this addendum)

- `memorizz` — https://github.com/RichmondAlake/memorizz (experimental
  memory-pattern library; MongoDB DevRel).
- Richmond Alake talk (MongoDB as "memory provider"; persona / toolbox /
  workflow / conversation / entity-memory taxonomy; Voyage AI embeddings +
  rerankers; co-presented with Letta / MemGPT's Charles Packer).
- `docs/2026-05-28-memory-architecture.md` (authority axis L1–L6);
  `docs/rfc/RFC-doc-and-memory-doctrine.md` (council-complete);
  `specs/concepts/{lessons,dreaming,tool_pack,allowed_tools}.md`.
- Cross-ref: ## SOTA we borrow from (MemGPT / Letta, Anthropic memory tool,
  LangMem anti-pattern); ## Priority (v3 — re-ranked) ranks 0–11.

## Sources

- Current roadmap: `docs/roadmap/current-the-agentry-way.md`
- Companion product track (R0 detail):
  `docs/roadmap/next-next-legacy-rescue-track.md`
- Captain doctrine: `docs/captain-doctrine.md`
- Dreaming spec: `specs/concepts/dreaming.md`
- Existing QoS-adjacent primitives: `dreaming.md ## OpsDispatcher`
  (#692), `dreaming.md ## Trigger` (4-variant taxonomy),
  `meta_captain_dispatcher` routing table
- Open backlog as of 2026-05-24 (forge `yg/agentry`, 50 open issues
  reviewed for officer / commandant / dreaming / composer / memory /
  observability clusters)
- Multi-session design conversation 2026-05-24 (officers as panel,
  doctrine-as-amendable, Samsung-portfolio strategy, "archivist as tier
  manager" — homonym, see **N5**: disambiguate the L5-danger context-tier
  manager from the L1-safe doctrine-archivist)
- **Council deliberation 2026-05-24** — 5-member adversarial team
  (cto-internal, cpmo, industrial-cto, geek-specialist, startup-cto).
  2-3 rounds of peer DMs each. Final verdicts + addenda + corrections
  synthesized into v2.
- **Conversation 2026-05-25 (v3 amendments)** — operator + Captain
  session: dreaming-rescue-QoS unification (three facets of one
  machine), Admiral / Captain / Officer hierarchy, per-target_repo
  doctrine ownership ("no cross-project contamination of specs"),
  Captain-per-target_repo + per-engagement lifecycle, Captain
  absorbed into N0
- qbot-core persona-stack roadmap (target-repo side, distinct from
  rescue):
  `~/workspaces/qbot-core/docs/roadmap/quant-persona-stack-and-fleet.md`
  (drafted 2026-05-25, PREVIEW, not ratified; trigger: Man AHL /
  Anthropic talk on systematic-trading skills governance)
- **Conversation 2026-05-25 (qbot persona stack as reference fleet)** —
  operator + Captain session: mapped qbot's 8 trading-domain personas
  to agentry role primitives, framed agentry-as-unblocker tying qbot
  persona-stack evolution to agentry bridge maturation (B1 / B4 / B5 /
  B8 / B11 / N7); distinct from rescue track (rescue against qbot-core
  is covered by the legacy-rescue companion doc § First testbed —
  qbot-core)
- Competitive memory benchmark:
  - MemGPT/Letta tier model — https://docs.letta.com
  - Letta sleep-time agents — https://www.letta.com/blog/sleep-time-compute
  - Letta archival dedup — https://github.com/letta-ai/letta/issues/3116
  - Anthropic memory tool — https://platform.claude.com/docs/en/agents-and-tools/tool-use/memory-tool
  - Claude Managed Agents memory (public beta April 2026)
  - Reflexion — https://arxiv.org/abs/2303.11366
  - AgeMem / MemMachine — arxiv 2603.x / 2604.x
  - LangMem coupling anti-pattern — https://langchain-ai.github.io/langmem/
- Network QoS (DiffServ): RFC 2475 — https://datatracker.ietf.org/doc/html/rfc2475
- Repo ground-truth (verified 2026-05-24): zero per-role success
  metrics, zero dogfood gate in CI, zero `Spawner` contract tests,
  trace per-brief but no cross-brief aggregation.
