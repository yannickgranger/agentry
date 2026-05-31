---
status: draft
code_landing_pr: null
council: ratified-with-revisions 2026-05-31 (abstraction-review-council, 5 lenses)
b1_specced_in: specs/concepts/review.md (## ReviewFinding — #### Abstraction review;
  INV-review-premature-abstraction-carveout; INV-review-premature-abstraction-actionable-blocker)
b2_status: deferred — build only if B1 miss-rate justifies it
---

> **B1 (the ship-first slice) is now spec'd in `specs/concepts/review.md`** as a
> `premature_abstraction` sub-rule of the design bucket plus two operational
> invariants. This document is retained as (a) the council decision record and
> (b) the deferred-B2 deterministic-recall-aid spec. Promote the B2 sections
> into `specs/concepts/` only in the PR that lands B2's pub items, per
> `specs/dialect.md ## Drafts`.

# Abstraction review

The candidate bounded capability that owns *judging whether a
newly-introduced abstraction earns its keep*. The reviewed property:
an abstraction added by a coder is flagged when it satisfies **both**
predicates —

1. **No SOLID principle is served** — a reviewer cannot name a concrete
   S/O/L/I/D principle the abstraction advances *in this codebase*
   (`null`), and
2. **It is YAGNI / single-use** — speculative generality: a trait with
   one impl and no second in sight, a generic instantiated with one
   concrete type, a `Box<dyn Trait>` with one constructor, a
   factory/builder/wrapper around a single constructor with no varying
   behaviour, a strategy/policy with one strategy, a config knob nothing
   reads, an indirection layer that only forwards.

`null` **AND** single-use ⇒ flag. Either alone ⇒ keep (a single-impl
trait serving DIP at a port boundary is correct; an abstraction with a
second consumer is not speculative).

This is the code-side shadow of agentry's own authoring doctrine
(CLAUDE.md `## §4 Step 0b` — *"CREATE is the rarest decision"*;
`feedback_claude_coder_biases` names premature abstraction a coder
failure mode). Nothing in the review fan checks it today:
`reviewer-mechanical` measures metric thresholds, the `ac-verifier-*`
tier checks acceptance-criteria satisfaction, and `reviewer-claude`
*could* catch it but has no rubric line for it.

---

## Council verdict (2026-05-31)

Five lenses reviewed this draft against the live source, not its own
summaries. **Unanimous on the design choice: Design B (EXTEND
`reviewer-claude`), not Design A (new role).** `clean-arch`, `solid`,
`ddd` = RATIFY-B; `rust`, `failure` = REVISE (= "B is right, the draft
over-claims its mechanism and under-specifies failure" — not a
rejection of B).

The decisive argument (every lens reached it independently): **Design A
fails this capability's own test.** A new cheap-tier role whose only
non-deterministic job is the SOLID-principle judgment that
`reviewer-claude` already performs, with worse context, is a
single-use indirection serving no nameable principle — the exact smell
this reviewer exists to flag, applied reflexively to the roster.
`solid`'s deciding criterion: *a cheap upstream filter earns its slot
only when it adds structural recall the strong tier cannot match
cheaply; this one adds none.*

The two REVISE lenses forced material corrections to the **mechanism**
and **failure** sections below; the original draft's detector substrate
was partly fabricated. Those corrections are now folded in, and the
recommendation is sharpened into two slices (B1 ships first; B2 is
deferred until B1 proves insufficient — applying the capability's own
YAGNI discipline to its own rollout).

---

## Distinct from (boundary statements)

- **`ac_verifier.md`** — owns *AC satisfaction*. Orthogonal: a diff can
  meet every AC and still introduce a premature abstraction. (Also the
  model for the "Distinct from" style used here.)
- **`reviewer_fence.md ## FenceKind`** — owns *deterministic metric
  thresholds*, every row **Blocker-by-construction**
  (INV-reviewer_fence-threshold-comparison). The single-use signal is
  **not** a threshold breach and **must not** be a Blocker fence row:
  single-impl is the legitimate shape of a DIP port, so a structural
  match alone is `Warn`, never a gate.
- **`reviewer_fence.md ## RaQueryPrePass` / `ra_query.md`** — owns the
  informational ra-query pre-pass that folds findings into
  `reviewer-claude`'s prompt as `mech_summary` (so architectural review
  does not re-flag mechanical issues). **This is the plumbing B2
  reuses** — no new pre-pass is introduced (Added per `ddd`). Note B2
  reuses the *prompt-fold* path only, not the finding-emission path: its
  candidates are internal prompt input, never wire findings (closed-loop
  rule below).
- **`review.md ## ReviewFinding` `category` (free-form string)** — the
  Review bounded context owns all gate findings. `premature_abstraction`
  is a *named value* of the existing `category` field, NOT a new concept
  doc. (See Concept ownership below.)
- **`precommit_callers_gate.md` / the `CallersZero` fence** — owns
  *zero-caller* new pubs (dead-on-arrival, Blocker). Abstraction review
  owns *exactly-one*-use (premature indirection, Blocker-on-confirm).
  Disjoint by construction: 0 = dead (mechanical owns), 1 = premature.

## Concept ownership (DDD lens, ratified)

EXTEND `review.md` — do **not** CREATE a concept doc. The CREATE
zero-owner grep (6 searches across 46 `specs/concepts/` files) found no
existing owner of "premature_abstraction", but the second CREATE
predicate fails: the concept is expressible by extending `review.md`
without blurring its bounded context. `review.md:46` declares `category`
as a free-form string (`lint, test, fmt, arch, design`); a documented
`premature_abstraction` value is a string literal — **no new pub type,
therefore no graph-specs `##` heading obligation** (`dialect.md`: the
gate requires `## heading ↔ pub type`; a category value needs neither).
One owning context (Review), one emitter (`reviewer-claude`, carve-out
constrained), one detector (B2). No split-brain, no homonym.

---

## The decision (settled): EXTEND, two slices

The capability decomposes into a **structural fact** (is the
abstraction single-use?) and a **judgment** (SOLID-principle-or-`null`).
Per the review-workflow map the judgment belongs to `reviewer-claude`
(the strong backstop that already owns `design` findings and is the only
node that degrades to `Failed` rather than silently passing). The
structural fact is a *recall aid*, not the gate.

### Slice B1 — ship first (rubric-only, zero new substrate)

1. **EXTEND `review.md`**: document `category:"premature_abstraction"`.
2. **One rubric paragraph** in `reviewer-claude`'s review prompt
   (`build_review_prompt_with_mechanical_findings`, fed in
   `reviewer_claude_runner.rs:121-127`): "For each newly-introduced
   abstraction in the diff, name the SOLID principle it serves *in this
   codebase*, or `null`. If `null` AND it has a single use/impl AND it
   is not a port/DIP boundary, emit a `category:"premature_abstraction"`
   Blocker. **You MUST populate at least one `requirements` entry**
   (e.g. "inline X; reintroduce when a second consumer/impl appears");
   an empty-`requirements` Blocker is silently dropped (see Failure
   modes). Do **not** emit this category except for an abstraction you
   can point at in the diff."

B1 delivers the capability immediately, judged by the tier already paid
for on every brief. No new role, no new binary, no topology change, no
detector, no new spec heading. This is the minimum that works.

### Slice B2 — defer until B1 demonstrably misses things (deterministic recall aid)

B1's blind spot: `reviewer-claude` may overlook an abstraction whose
single-use-ness is only visible workspace-wide (one impl in a *different*
file). B2 adds a deterministic *attention-directing* candidate pass —
**only if B1's miss-rate justifies it.** B2 is itself subject to this
capability's test: build it only when a second need exists.

**B2 mechanism (corrected by the `rust` lens — the original draft was
wrong here):**

- The detector runs **inside `reviewer-claude`** via the existing
  `ra_query_pre_pass` seam (a new `prepass_single_use_candidates()` in
  `precommit_gate.rs`). **Closed-loop correction (post-council, ratified
  by the operator):** the structural pass produces **prompt candidates,
  not `ReviewFinding`s.** Producer and consumer are the same role
  (`reviewer-claude`), so a candidate is an in-process hand-off — folded
  into the review prompt as attention input, exactly like the existing
  `mech_summary`. It MUST NOT be emitted as a `Warn` `ReviewFinding`: a
  `Warn` premature_abstraction finding routes to no actor (the coder
  harvests only Blockers; the daemon ignores warnings) — i.e. a warning
  into the void, which `review.md ## ReviewFinding` INV-review-premature-
  abstraction-closed-loop forbids. The only wire finding this capability
  ever emits is the confirmed **`Blocker`** from B1's judgment, which
  routes to coder rework. Candidate→confirm counts (raised vs. confirmed)
  are an `emit_event` trace line for tuning the proxy, never a finding.
- It uses **`ra-query` `PubSurface` + `Callers` only.** `ra-query` has
  exactly six subcommands (`Callers, Unwraps, Complexity, Clones,
  PubSurface, CrateHealth` — `ra_query.rs:19-32`); **there is no
  `traits`/`shapes` subcommand** (the original draft fabricated these).
  The feasible proxy: `PubSurface` enumerates newly-introduced pub
  traits/structs in the diff; `Callers` counts call-sites per method
  position. "New pub trait whose methods have ≤1 call-site" is a
  **recall-biased approximation** of single-use, not an exact impl
  count — and that is acceptable, because B2 only over-flags candidates
  for B1's judgment to confirm or drop.
- **Exact impl-counting is NOT available today.** cfdb's graph has only
  `:Item(qname,crate,file,line,is_test,kind)` and
  `:CallSite(callee_path,…)` via `[:INVOKES_AT]` — **no
  `:Impl`/`:Trait`/`:IMPLEMENTS` nodes** (verified across all 38
  `.cfdb/queries/*.cypher`). Counting "impl-blocks-per-trait" or
  "instantiations-per-generic" requires a **precursor brief that extends
  the cfdb extractor** to emit those nodes; that would let an exact
  cypher run in `reviewer-mechanical` (the only role that mounts cfdb —
  `reviewer-claude` mounts `ra-query`, not cfdb). Out of scope until B1
  + the PubSurface/Callers proxy prove insufficient.
- **Second-consumer requirement (clean-arch + ddd lenses):** if B2's
  rule/query has only the pre-pass as consumer, the rule is itself a
  single-use abstraction — failing this capability's own predicate. B2
  MUST also feed the `quality-fast ra-query-coverage` metric
  (`ra_query.md ## CoverageMetric`) so the rule has a second consumer.
- **Port exemption MUST be structural, not a comment (rust + failure
  lenses):** cfdb/ra-query do **not** read `//` comment text (confirmed:
  `arch-ban-phase-name-strings.cypher:21`, `arch-ban-redis-streams-in-
  application.cypher:26-28`). A "justification comment" exemption is
  dead — the detector would fire regardless. The DIP-port exemption must
  key on a structural predicate (file path under `ports/` / `port.rs`,
  or a port naming convention), or be omitted entirely and left to B1's
  LLM judgment (which *can* read intent). Default: omit the structural
  exemption and rely on B1's "is not a port/DIP boundary" judgment —
  safe because the structural pass **emits no finding at all** (it only
  adds prompt candidates), so a port can never block on the structural
  pass alone; the `Blocker` only exists after B1 confirms.

---

## Why not Design A (new cheap-tier role) — recorded for posterity

A would add `abstraction-sentinel-agentry` on the `coder → … →
reviewer-claude` fan. The council rejected it:

- **Position (clean-arch):** the `ac-verifier-*` slot is for *factual*
  bounded checks (AC satisfaction); SOLID-principle judgment is *design
  judgment*. A places a judgment node in a fact-check slot.
- **No marginal recall (solid):** the deterministic proxy already
  supplies recall; A's cheap model only re-does the judgment the strong
  tier makes better.
- **Not real reuse (clean-arch + rust):** `ac-verifier-runner` parses
  only `--provider` (`ac_verifier_runner.rs:177-207`); `--mode
  abstraction` needs a new parse branch, a new `SYSTEM_PROMPT`, a new
  `Input`, and a new `Outcome` mapping — a forked binary, and the
  `--mode` flag is itself a single-strategy premature abstraction.
- **Cost:** a tenth fleet member + a topology v-bump + a new
  message-graph edge, for a concern B1 covers with one paragraph.

---

## Precedence & dedup

- **vs `CallersZero` fence:** 0 callers ⇒ `reviewer-mechanical` (dead
  pub); exactly-1 ⇒ abstraction review (premature). B2's pass filters
  out 0-count items before surfacing candidates so the two never
  double-report. (`failure` lens: this disjointness must be specified
  precisely in the B2 query — a count of 1 at a single site, not "≥0".)
- **vs `reviewer-claude` de-novo `design` findings:** premature
  abstraction is raised **only** under `category:"premature_abstraction"`
  per the B1 negative instruction. This is a *prompt constraint*, not a
  structurally-enforced invariant (`failure` + `clean-arch`): it makes
  intent reviewable and deviations traceable, but a malformed LLM
  response could still mislabel. Acceptable for a `category` sub-rule;
  flagged, not hidden.

## Failure modes (corrected per `failure` lens — degrade-open asymmetry)

The original table conflated three `ra-query` outcomes. Corrected:

| Failure | Behaviour (B1 / B2) | Premature abstraction caught? |
|---|---|---|
| `ra-query` `BinaryMissing` | B2 pre-pass skips (emits `ra-query pre-pass skipped`); B1 LLM-only review still runs | B1: yes (judgment unaffected). B2 aid: no, but degrade-open is correct (`ra_query.md ## RaQueryUnavailable`) |
| `ra-query` `ProcessFailed` / `MalformedJson` | **`run_fence` fail-closes → one `ra_query_unavailable` Blocker → `ReworkNeeded` for a substrate reason** (`precommit_gate.rs:808-826`). NOT a degrade-open skip. | Brief stuck in rework on substrate, not on this finding. Pre-existing `run_fence` behaviour — this capability does not change it but must not overstate safety. |
| cfdb stale / empty (only if the cfdb precursor is built) | empty candidate set → no aid | B1 judgment still runs; B2 MUST emit a `{"msg":"abstraction-detector skipped","reason":"candidate set empty — DB may be stale"}` event so staleness is not silent |
| `reviewer-claude` itself fails (`claude -p` non-zero) | `EventVerdict::Failed`, no rework (`reviewer_claude_runner.rs:300-314`) | No — terminal `Failed`, human/captain intervenes. True of all reviewer-claude concerns. |
| `premature_abstraction` Blocker with empty `requirements`+`prohibitions` | **dropped by `#311 drop_empty_blocker_findings` (`precommit_gate.rs:565-574`) → flips `ReworkNeeded`→`Shipped`** | **No — silently disabled.** Hence the B1 mandate: every such Blocker MUST carry ≥1 `requirements` entry. |

In no case does a substrate hiccup strand a brief *on this concern*; the
only Blocker path is `reviewer-claude` confirming a real `null`-principle
single-use abstraction with a populated `requirements`.

## Language routing (Rust vs other target repos)

The deterministic aid (B2) is `ra-query`-backed → **Rust only**. For
non-Rust target repos there is no `ra-query`, so B2 cannot run and the
capability is **B1-only** (pure LLM judgment) — which is fine, B1 is the
load-bearing slice. This inverts the naive "Rust needs the stronger
tier": Rust is the *easy* case (it gets a deterministic recall aid);
non-Rust simply leans on B1's judgment.

## Open items the landing brief(s) must resolve

1. B1 first; measure miss-rate before building B2 at all.
2. B2's port-exemption: structural predicate vs omit-and-rely-on-B1
   (default: omit).
3. Exact impl-counting = a separate precursor that extends the cfdb
   extractor with `:Impl`/`:Trait`/`:IMPLEMENTS`; only if the
   PubSurface/Callers proxy proves too noisy.
4. B2's rule needs its second consumer (`quality-fast` coverage) in the
   same PR, or it is itself the smell.

---

## Test plan (ratified 2026-05-31 — split: gate vs. eval)

The instinct "have the coder introduce deliberate over-engineering, watch
it get confirmed, then remove it" conflates two things with opposite
testability. It is split:

### The GATE — deterministic mechanism test (closes the loop, runs every CI)

The load-bearing property is **routing**, not judgment: *a confirmed
`premature_abstraction` Blocker reaches the coder as rework.* This is
fully deterministic and must be a behavioural test with **no live LLM**:

1. Construct a `ReviewFinding { category:"premature_abstraction",
   severity: Blocker, requirements:[<non-empty>], origin: Model }`.
2. Assert `emit_final_verdict` (or its pure core) yields
   `EventVerdict::ReworkNeeded` (`reviewer_claude_runner.rs:349-368`).
3. Assert the finding lands in `team_context.messages[].payload.findings[]`
   and `collect_blocker_findings` harvests it into a `PriorFinding` with
   the `requirements` preserved.
4. Assert `build_rework_banner` renders the `requirements` text into the
   banner the next coder iteration reads (`runner.md ## PriorFinding`).
5. **Negative:** assert a `Warn`-severity premature_abstraction finding
   is NOT harvested by the coder and does NOT trigger rework — i.e. the
   closed-loop invariant holds (no warning into the void).

This is the `enforced-by` of INV-review-premature-abstraction-closed-loop.
It gates because it cannot flake — it asserts wiring, not a model verdict.

### The EVAL — over-engineering canary (measures judgment, never gates)

A canary that asks the coder to introduce genuine over-engineering and
checks `reviewer-claude` confirms it tests the *judgment* step — a
claude-max verdict, stochastic even at temp 0. It MUST be an offline /
periodic eval that **reports** B1 precision/recall, never a pass/fail CI
gate: a gate here would red-flag on model drift (the model phrasing
"arguably serves OCP" instead of `null`), not on broken code. "Coder then
removes the canary" is a second live LLM step — doubling the flake — so
it belongs only in the eval, never the gate. Park it; build it after B1
ships and only to tune the rubric.

**Authoring note (Captain mode):** both are code. The Captain does not
author them; they are obligations of the implementing coder brief — the
GATE test ships in the B1 PR (it is the invariant's `enforced-by`), the
EVAL is a separate later brief.
