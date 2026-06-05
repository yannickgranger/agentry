# RFC — Frame confrontation (FRAME-REVIEW)

**Status: DRAFT — council-cleared 2026-06-05, 5/5 APPROVE** (dogfood of draft→council→dry-run→revise→council).
**Owning issues:** the FRAME-REVIEW core rides **P2 #475** (the in-agentry mission loop, not yet in
`seed/topologies/`). The coder recon-lens enrichment (§9) is **deferred** to a new execution-path issue,
sequenced after FRAME-REVIEW step-1 dogfood. Without the #475 anchor the core is direction-setting outside
the active roadmap (`CLAUDE.md ## Active roadmap`); with it, the core is **roadmap-additive** (one P2
mission-stage) and contests no existing slice.

Proposes that the Captain's spec-centric **frame** be confronted against the real code tree by an
**independent code-centric view** *before* it costs a coder cycle. Thesis: the Captain is the fleet's
single highest-leverage bottleneck and source of misses, because every existing gate checks
*existence/structure* and none checks *intent-vs-code semantics*. The change is one narrow CREATE
(`FrameReview`); everything it touches is REUSE/EXTEND of machinery agentry already has.

**v1→v2 (what the council + dry-runs changed):** (a) **scope split** — the coder recon-lens enrichment,
where every blocker lived, is deferred to §9; the ratifiable core is FRAME-REVIEW only. (b) `mission.md`
is **ratified**, so FrameReview is a gated EXTEND-of-ratified-concept, not a draft edit. (c) the §5 safety
story was overclaimed and is rewritten honest. (d) the CREATE now carries its verbatim search trail (§3)
and a written "why not EXTEND `recon_gate`" (§4). (e) the `discovery.json` schema REUSE — itself a latent
split-brain — is **dropped** in favor of a bespoke lens schema (§9). Full delta log: Appendix A.

## 1 — The gap

**Every gate today is existence/structure; none is semantic.** Intake Gates 1–6
(`intake_validation.rs`), `captain_freshness` (Missing/OutOfRange/Renamed ref drift), Gate-6 anchor
resolution (`anchor_resolver.md`) — all answer "does this qname resolve / is this ref stale / does the
topology carry a verifier." **None answers "does the frame's *intent* match what the code's shape
implies."** A misframed brief — correct refs, wrong approach — passes every gate and surfaces only
*after* dispatch, costing a full coder + rework cycle.

**The Captain is the bottleneck.** It is spec-centric and structurally distant from the code; its
framing quality caps fleet correctness. Optimising downstream of a wrong frame optimises the
non-bottleneck.

**The two-view confrontation was abandoned at the wrong layer.** The original design let the coder
disagree on semantics post-dispatch. It drowned: Captain *discovery-gap noise* and *genuine spec-vs-code
tension* arrived through one channel, indistinguishable, each costing a dispatch cycle to surface. The
fix is not coder strictness — it is moving the confrontation **upstream of dispatch**, where a dedicated
code-centric view separates the two cheaply, *before* any coder tokens are spent.

## 2 — Anti-split-brain ownership map (core)

Governing constraint (operator, this session): **no split-braining with what agentry already has.**
Every row is REUSE/EXTEND against a cited owner; **exactly one row is CREATE** — the only concept the
`specs/concepts/` grep returns no owner for (search trail in §3).

| Surface | Owner today | This RFC |
|---|---|---|
| Factual frame correction (ref moved/renamed/stale) | `captain_freshness.md`; `run_verb_freshness_gate` (`captain.rs`) | **REUSE** — facts already decided here; FrameReview delegates the factual half |
| Anchor existence at dispatch | `anchor_resolver.md`; intake Gate-6 | **REUSE** — cited, never re-implemented |
| Captain authoring priors (cfdb candidates, spec sections) | `captain_ground.md` | **REUSE** — feeds *authoring*; FrameReview reviews the *authored* frame (distinct phase; interaction protocol in §3) |
| Mission loop FRAME→DISPATCH seam | **`specs/concepts/mission.md` (RATIFIED, PR #1523)** | **EXTEND-a-ratified-concept** — insert the FrameReview stage; gated, graph-specs 2-way checked (implementing pub type lands same PR) |
| **Semantic confrontation of frame *intent* vs code shape** | — *(§3 search trail: zero owner across 50 files)* | **CREATE — `FrameReview`** (the one uncovered concept) |

### Rejected to avoid split-brain
- **A new ENRICH role in `agentry-self-host-v0`.** Rejected — duplicates the archaeologist role and the
  coder recon pass, and proliferates a role into the hot path. The independent view is carried by
  FrameReview *upstream*; execution-time enrichment, if pursued, EXTENDs the existing recon pass (§9).
- **A new factual ref-checker in FrameReview.** Rejected — `captain_freshness` owns ref drift.
- **Reusing the `discovery.json` candidate schema for the lens** (was a v1 REUSE row). **Rejected** — the
  schema has *no* `specs/concepts/` owner; borrowing it into the coder-recon context forms an unspecced
  shared kernel (same `candidates` key, different consumer/semantics). §9 uses a bespoke lens schema.

## 3 — `FrameReview` — the one CREATE

A code-centric pass that reads the real tree and confronts the Captain's authored frame's **intent**
(not its refs' existence). Runs in the mission loop **between FRAME and DISPATCH** (`mission.md ## The
loop`: …SELECT → FRAME → **FrameReview** → DISPATCH …). Two output modes, different authority:

- **Factual correction → decided.** A ref the frame names moved/renamed → corrected. **Delegated to
  `captain_freshness`** (REUSE); FrameReview does not re-own facts.
- **Semantic tension → surfaced, located, annotated — never decided.** Intent conflicts with code shape
  (frame says CREATE but a canonical resolver exists; the verb's approach fights an enforced invariant).
  FrameReview emits the tension pinned to `file:line`; it does **not** resolve it.

**Emit-only invariant (schema-enforced, not hoped).** `FrameReview`'s output type carries *only*
`(tension, location, annotation)` tuples — there is **no `corrected_frame` field**. It is structurally
incapable of authoring a frame, exactly as `ReconDecision` carries only `citations`. Resolution stays
where doctrine puts it: back to the Captain's FRAME (re-author) or forward to the coder as an annotated
prior (`build_coder_prompt` equilibrium). Deciding upstream would re-create the abandoned failure (a new
oracle silently swallowing the confrontation) — the invariant forbids it at the type level.

**Interaction protocols (no overlapping authority):**
- *vs `captain_ground`:* FrameReview takes the *authored* brief as input; it does not re-run
  `captain_ground`. A tension on a qname `captain_ground` surfaced as a candidate is escalated as a
  **reframe signal**, never as a `captain_freshness` factual correction.
- *vs `captain_freshness`:* facts → `captain_freshness`; semantic tensions → FrameReview. Disjoint.

**CREATE evidence trail** (per `CLAUDE.md ## Spec-first discipline` — "CREATE is the rarest decision"):
- Searches run across all 50 `specs/concepts/*.md`: `intent.*(vs|against|match).*code`, `frame.review`,
  `confront`, `semantic`, `brief.*review`, `discovery`, `enrich`, `lens` — **zero owner** for
  "intent-vs-code semantic confrontation of an authored frame."
- Nearest adjacents, all distinct: `captain_freshness` (ref drift — factual, not semantic);
  `recon_gate` (coder's read-before-write proof — post-dispatch, coder-self); `preflight_criterion`
  (`success_criteria` well-formedness — pre-planner, content smell); `specs/drafts/abstraction_review`
  (does a *shipped* abstraction earn its keep — post-code, not pre-dispatch frame).

## 4 — Why not EXTEND `recon_gate` (bounded-context argument)

`recon_gate` is the strongest CREATE-avoidance candidate (it already owns a "code contradicts the
verb's file:line/mechanism" concept). It is nonetheless a **different bounded context**:

| | `recon_gate` | `FrameReview` |
|---|---|---|
| actor | the coder (self-grounding) | an independent review agent |
| time | post-dispatch | pre-dispatch |
| view | single (the coder's own) | independent of the coder |
| purpose | prove the coder read before writing | catch misframing before it costs a cycle |

EXTENDing `recon_gate` to add an upstream, pre-dispatch, independent mode would make one concept own two
confrontations at two altitudes with two actors — the precise blur the bounded-context test forbids.
Hence CREATE. (`FrameReview` and `recon_gate` *compose*: FrameReview catches frame errors cheaply
upstream; the coder recon pass stays the coder's own downstream grounding.)

## 5 — Safety (honest): FRAME-REVIEW removes nothing

FRAME-REVIEW **adds** a confrontation and **removes nothing** from the coder. It does not touch the
coder's discovery, the recon gate, or any execution path — so the operator's "reducing coder discovery
is dangerous" concern **does not apply to this core**; it applies to the deferred enrichment (§9), which
is where that risk and its honest caveats live.

The only failure mode FRAME-REVIEW introduces is **false confidence** (a passing review read as "the
frame is correct," lowering downstream scrutiny). Mitigations: (a) the emit-only invariant (§3) keeps it
a *filter that surfaces*, never an *approver that certifies*; (b) it produces tensions, not a verdict —
there is no "PASS" stamp to over-trust; (c) downstream verification (reviewer tier) is unchanged.

## 6 — Spec & code changes (core)

| Change | Kind | Where |
|---|---|---|
| `FrameReview` concept (intent-vs-code; decide-facts/surface-tensions; emit-only) | **CREATE** | `specs/concepts/frame_review.md` via `/pre-council`, landing the implementing pub type same PR (graph-specs 2-way) |
| Insert FrameReview into the loop | **EXTEND-ratified** | `specs/concepts/mission.md` (gated; graph-specs-checked) |
| FrameReview as a mission-loop node | **WIRE** | `agentry-captain-mission-v0` topology (created by #475) |

No execution-topology change. No coder/recon change. No new safety machinery.

## 7 — Sequencing (bottleneck-first)

1. **FRAME-REVIEW, light, today.** A code-centric review sub-agent the *current* interactive Captain
   runs over a drafted brief before `captain dispatch`. Needs no mission topology (confirmed: it is a
   sub-agent reading `/workspace`, presupposing no unbuilt machinery). **What graduates vs what is
   discarded:** the FrameReview *contract* (intent-vs-code, decide-facts-delegate/surface-tensions-never-
   decide, emit-only) graduates verbatim to step 2; only the *invocation harness* (interactive sub-agent
   → mission-loop node) is replaced. Step 1 is a doctrine-legal dogfood, not throwaway.
2. **FRAME-REVIEW, formal.** Folds into the P2 #475 mission loop as the FRAME→DISPATCH stage. **Hard
   dependency:** `agentry-captain-mission-v0` must be seeded first; it cannot be approximated in
   `agentry-self-host-v0` (no message-graph slot).
3. **Coder recon-lens enrichment (§9).** Deferred — after step-1 dogfood validates the bottleneck claim.

## 8 — Open questions (post-dry-run)

- **Q1 — Independent view at execution time.** The core moves the independent view entirely upstream
  (FrameReview). Is one upstream independent view + coder-self recon sufficient, or does losing an
  execution-time independent view justify the role-proliferation §2 rejected? (Resolved-enough to defer:
  §9 keeps execution-time enrichment coder-self, no independent role.)
- **Q4 — False confidence.** §5 mitigations (emit-only, no PASS stamp) — sufficient, or is an explicit
  "FrameReview is not a verdict" banner needed in the mission-loop trace?
- **Q5 — Cost on small briefs.** FrameReview is a per-brief code-centric pass. Gate its depth on the
  read-surface estimate that already drives brief-splitting, so small briefs skip it?

## 9 — Deferred: coder recon-lens enrichment (constrained spec for the follow-up)

Not in the ratifiable core. Deferred because every council blocker lived here and it carries real cost.
The dry-runs (Appendix A) reduce it to a well-bounded follow-up with these **fixed constraints**:

- **Shape:** the existing coder recon pass (`recon_phase` two-pass) additionally emits a **bespoke**
  `{"focus":[{"path","why"}]}` key in `/recon/decision.json` (NOT the `discovery.json` schema — that
  reuse is a split-brain). Owned by an EXTEND section in `recon_gate.md`.
- **Injection:** lowest-blast path is **2 files / 1 crate / zero `orchestrator-types` change** — read the
  key via `serde_json::Value` in `coder_claude_runner.rs` at write-pass startup (missing key = empty =
  unchanged behavior) + one `lens_hint: &str` param on `build_coder_prompt` + a `build_recon_prompt`
  text addition.
- **Advisory by construction:** the recon gate has no `deny_unknown_fields`, so the lens key is ignored
  by the gate; the lens never gates. Provenance guard in the prompt: *"this map is from your own recon
  pass, advisory — `/workspace` is ground truth"* (NOT attributed to the Captain — brief-idiom guard).
- **Activation cost:** the lens requires `recon_phase: true` on the coder role, which is **universal**
  (no per-brief path without new code) and **adds a full extra LLM read pass per coder dispatch**. It
  **shifts the per-brief budget baseline** — `CLAUDE.md ## Per-brief budget evaluation` must be updated
  when this lands (the 1200s default under-budgets a two-pass brief; daemon ceiling 2400s already sized).
- **Honest safety ceiling:** the recon gate proves *citation-shape, not comprehension* — it checks span
  validity, never relevance. A wrong-but-valid-span lens passes; the real fence against a wrong lens is
  the **downstream reviewer tier**, not the recon gate. The enrichment therefore *seeds* discovery and is
  caught-if-wrong by review — it does not *guarantee* the coder read the right code. This caveat must be
  stated in the follow-up RFC, not papered over.
- **Open follow-up gap:** forwarded-tension encoding — the brief payload has no field for a FrameReview
  tension forwarded to the coder. Minimal proposal: a `forwarded_tensions: Vec<(location, annotation)>`
  on the payload, or carry it in the `team_context.messages` rework channel. Decide in the follow-up.

## 10 — Relation to existing work

- Builds on `RFC-captain-mission-and-valuation-seam.md` (FrameReview is a new stage in that ratified loop).
- Reuses `captain_freshness` (facts), `anchor_resolver`/Gate-6 (anchor existence), `captain_ground`
  (authoring priors) — all cited, none re-implemented.
- §9 reuses the `recon_gate` two-pass lifecycle and the #1569 recon equilibrium wholesale.
- §9 extends `CLAUDE.md ## Per-brief budget evaluation` with a context-occupancy/two-pass dimension.

## Appendix A — Dogfood delta log (v1 → v2)

Council (5-lens agent team) + 2 implementation dry-runs. Verdict: REVISE (4) / conditional APPROVE (1).

| Source | Finding | v2 resolution |
|---|---|---|
| splitbrain | `discovery.json` schema REUSE is an unspecced cross-context borrow (latent split-brain) | dropped; bespoke `{focus:[{path,why}]}` schema (§9), owned by `recon_gate` EXTEND |
| splitbrain / runtime | lens artifact identity (ride `ReconDecision` vs separate file) unresolved | dry-run 1: separate key via `Value`, 2 files/1 crate, zero type change (§9) |
| adversarial / runtime | §5 fence dormant + citation-validity-not-relevance | dry-runs confirmed in code; §5 rewritten (core removes nothing); §9 states the honest ceiling |
| doctrine | `mission.md` ratified, not draft → FrameReview is gated EXTEND | fixed §2/§6 |
| doctrine / splitbrain | CREATE under-cited | §3 search trail + §4 "why not EXTEND recon_gate" |
| altitude / adversarial | "surface never decide" unenforced; lens provenance | §3 emit-only invariant (no `corrected_frame` field); §9 provenance guard |
| doctrine | coder-enrichment un-anchored; step-1 throwaway risk | §9 deferral to a new issue; §7 contract-graduates/harness-discarded made explicit |
| altitude | forwarded-tension encoding gap | §9 open follow-up gap with minimal proposal |
| dry-run 2 | recon activation universal + budget-baseline shift | §9 activation-cost constraint |
