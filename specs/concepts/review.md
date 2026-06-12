# Review

The bounded context that owns *structured findings from any quality gate*.
Produced by any role that acts as a gate — reviewer containers today,
coder exitpoints and ci-watcher tomorrow. Consumed by the daemon's rework
loop, which routes findings back to the upstream worker via the team's
`message_graph`.

Distinct from `outcome::Verdict` — a `Verdict` is the terminal record for
a role (one per role run); a `ReviewFinding` is a single actionable issue
within a run (zero or many per role run). Distinct from `lessons::Lesson`,
which folds recurring patterns across many runs — a `ReviewFinding` is
transient per gate, a `Lesson` is persistent across briefs.

## Severity

The two-level consequence axis. `Blocker` triggers daemon rework.
`Warn` is informational; the daemon does not act on warnings.

Producers decide: a role that only has warnings to report emits
`VerdictKind::Shipped` with the warnings attached to its outbox, not
`VerdictKind::ReworkNeeded`. This keeps the daemon's rework decision
simple — if the verdict variant says rework, it means rework.

## FindingOrigin

Who produced the finding. Two variants:

- `Mechanical` — a deterministic tool (cargo fmt, cargo clippy, cargo
  test, scripts/arch-check.sh, quality-fast). Names the `tool` binary
  and optionally the specific `rule` (lint name, test name).
- `Model` — an LLM-driven reviewer. Names the `reviewer_agent_id` for
  traceability back to the agent's trace stream.

Dashboards and chain triggers branch on origin without parsing
`message`. A fleet-wide lint-rule frequency report reads
`Mechanical.rule`; a reviewer-bias audit reads `Model.reviewer_agent_id`.

## ReviewFinding

One actionable issue against a candidate change. Fields:

- `file`, `line` — source location. Optional in general, but a `Model`-origin
  `Blocker` MUST carry a `file` (see INV-review-model-blocker-grounded) — a
  subjective verifier cannot force a rework it cannot point to.
- `severity` — Blocker or Warn
- `origin` — Mechanical or Model
- `category` — free-form string (lint, test, fmt, arch, design, `premature_abstraction`)
- `message` — human-readable body
- `suggested_fix` — optional proposed remediation
- `prohibitions` — list of constraints the next coder iteration MUST NOT violate (populated by Blockers to anchor rework; empty for Warns)
- `requirements` — list of constraints the next coder iteration MUST satisfy (populated by Blockers to anchor rework; empty for Warns)

Round-trips through serde so the daemon can ship a finding inside a
`RoutedMessage.payload` to an upstream role on rework.

#### Substrate blockers

A **substrate blocker** is a `Mechanical` `Blocker` whose failure lies in the
reviewer's own fence tooling, NOT in the diff under review. The marker is a
rule name in the `SUBSTRATE_BLOCKER_RULES` registry — today the single member
`RA_QUERY_UNAVAILABLE_RULE` (`FindingOrigin::Mechanical { tool: "ra-query",
rule: "ra_query_unavailable" }`), emitted by the reviewer-side fail-closed
fence when `ra-query` itself could not run (spawn / non-zero exit / parse
failure) — `ra-query unavailable … substrate must be repaired`. The registry,
not a single literal, is the source of truth so the marker catches the *class*
of fence fail-closed signals: a future substrate signal (e.g. a `cfdb`-fence
fail-closed) is registered once and every consumer catches it by construction.
`ReviewFinding::is_substrate_blocker` membership-tests the registry; it is the
shared predicate consumed by the emit-side fence-skip filter, the daemon's
compile-round classifier, and the substrate-only rework router.

A substrate blocker has **no diff-attributable cause**: the coder has no
actionable change. Per `brief_retry_budget.md INV-InfraBlockerNoBump` a round
whose only Blocker is substrate is **infra-shaped** — it routes
`outcome.md ## ReworkRoute` `InfraFail` (via `findings_are_substrate_only`),
which MUST NOT consume a budget-bumping rework round and MUST NOT blind-respawn
the coder; it surfaces as a terminal failure carrying the faithful cause, not a
gamer verdict. And — the #1985 fix — a substrate blocker MUST NEVER be
classified compile-class or engagement-gated by the compile-oracle footprint
detector (`rework_dispatch::classify_compile_round`): a substrate-only round
never enters the footprint path, so a broken reviewer substrate cannot
terminate a healthy brief as a gamer (the scar:
brf_work_1917_composer_qname_grounding_v5 — a fail-closed `ra_query_unavailable`
terminated `compile_oracle_footprint` on round 1, gated against the coder's
irrelevant `mcp__ra-query__` usage).

**Mixed-round precedence — a genuine code Blocker dominates (decided, #1985).**
A round carrying BOTH a substrate blocker AND a `cargo` compile Blocker is NOT
substrate-only: the real failure keeps its normal `Rework` route and the
footprint classifier still runs on the cargo blocker. Rationale: the cargo
blocker is the reviewer's compile step, independent of the `ra-query` sidecar,
and is diff-attributable evidence regardless of substrate noise; and the
coder's OWN query tooling is its own sidecar, distinct from the reviewer's
broken substrate. Substrate noise must not launder a real compile failure into
a budget-neutral pass.

**Distinct from** a coder-actionable Mechanical blocker (`callers_zero`,
`pub_surface_unresolved`, a `cargo` compile error), which IS the diff's own
defect and is correctly budget-consuming.

#### Verb-fidelity rubric

Every fidelity judge — `reviewer-claude` (a gate-finding producer per this
spec's H1) and the coder-exitpoint self-review (the other gate-finding
producer) — raises a completeness finding ONLY for an **honest miss**: a verb
silently absent from the diff with no corresponding change and no recorded
rationale or disagreement. It MUST NOT raise a finding for:

- A **faithful reconciliation** (the coder's prerogative, recorded in the
  self-review rationale): the coder followed the real `/workspace` code over a
  spec detail it contradicted, still serving the verb's intent.
- A **real disagreement** (owned by the disagreement-park then captain-decide
  path): a conflict the coder could not cleanly resolve or a code/architecture
  smell the verb would force.

Classification authority: `agent_contract.md ## UnappliedVerb` — empty
`rationale` = honest miss; non-empty `rationale` = deliberate deviation for a
Captain decision. This sub-rule USES that classification; it does NOT redefine
it.

#### Abstraction review (the `premature_abstraction` design sub-rule)

A named value of `category` within the design bucket — owned here, not a
separate bounded context (the Review context owns every gate finding;
ratified by abstraction-review-council 2026-05-31). A finding flags a
newly-introduced abstraction that satisfies **both** predicates: (1) no
S/O/L/I/D principle is nameable for it in this codebase, **and** (2) it
is single-use / speculative — one impl with no second in sight, a
generic with one concrete instantiation, a `Box<dyn>` with one
constructor, a factory / wrapper / strategy / config-knob /
forwarding-layer with no varying behaviour. Either predicate alone ⇒
keep: a single-impl trait serving DIP at a port boundary is correct.

The judgment is owned by the strong reviewer (`reviewer-claude`) — the
only review role that reads module context and degrades to `Failed`
rather than silently passing. The **only** `premature_abstraction`
finding that ever reaches the wire is a `Blocker` on a confirmed
`null`-principle single-use abstraction, which the daemon routes back to
the coder as rework — the finding's `requirements` becomes the literal
rework instruction (`runner.md ## PriorFinding`). The closed loop
(reviewer → daemon → coder → re-review) is the point: **this sub-rule
emits no `Warn`-severity finding.** A `Warn` would route to no actor —
the coder harvests only `severity == "blocker"`, the daemon ignores
warnings — so the deterministic structural pass that surfaces candidates
(the deferred B2 recall aid) runs *inside* `reviewer-claude` and feeds
its prompt directly: a candidate is internal prompt input, never a wire
finding emitted into the void. Candidate→confirm telemetry (how many the
structural pass raised vs. how many the judgment confirmed) is an
`emit_event` trace line for tuning, never a `ReviewFinding`. The deferred
B2 aid is specified in `specs/drafts/abstraction_review.md` and is
**not** yet a code obligation.

Distinct from the `CallersZero` fence (`reviewer_fence.md ## FenceKind`):
0 callers = dead-on-arrival (mechanical, `Blocker`); exactly-1 use =
premature indirection (this sub-rule). Disjoint by construction.

#### Operational invariants

- INV-review-severity-blocker-triggers-rework: **`Severity::Blocker` triggers daemon rework; `Severity::Warn` does not.** Per ## Severity: the daemon does not act on warnings. Routing decision is made in the lifecycle driver after consuming a `ReviewFinding` via the role's outbox.
  [enforced-by: prose-only — `if finding.severity == Blocker { rework } else { ship }` in the lifecycle outcome-processing path; behavioural coverage in rework-routing tests; retire-when: tier0-severity-routing-via-typestate — when `Blocker` and `Warn` map to distinct outcome types that the FSM consumes structurally, the routing becomes type-driven]

- INV-review-producer-decides-rework: **A role that has only warnings to report emits `VerdictKind::Shipped` (not `ReworkNeeded`).** Per ## Severity: producers decide whether warnings warrant rework; the daemon's decision is simple — if the verdict variant says rework, it means rework. The role chooses; the daemon executes.
  [enforced-by: prose-only — reviewer-mechanical + reviewer-claude both follow this pattern in their seed scripts / runner logic; behavioural coverage in reviewer integration tests with warn-only output; retire-when: never — producer-side decision is a doctrine boundary preserving the daemon's simple-router design]

- INV-review-premature-abstraction-carveout: **A `premature_abstraction` finding is raised only as the design-bucket sub-rule (## Abstraction review), never as a second free-floating concern competing with the `design` category.** The Review context owns one emitter for the concept; `reviewer-claude`'s review prompt constrains it to a confirmed single-use candidate, not an open design opinion, so the same abstraction is never double-reported.
  [enforced-by: prose-only — reviewer-claude review-prompt rubric in `build_review_prompt_with_mechanical_findings`; behavioural coverage in reviewer-claude finding-category tests; retire-when: tier0-category-as-enum — when `category` becomes a closed enum, the carve-out becomes structural]

- INV-review-premature-abstraction-actionable-blocker: **A `premature_abstraction` Blocker MUST carry at least one `requirements` entry.** Per the #311 empty-finding fence (`drop_empty_blocker_findings`): a Blocker whose message + requirements + prohibitions are all empty is dropped and silently flips `ReworkNeeded`→`Shipped`, disabling the gate. An abstraction Blocker with no remediation requirement is a no-op and is forbidden.
  [enforced-by: prose-only — reviewer-claude review-prompt mandates a `requirements` entry for this category; `drop_empty_blocker_findings` in `precommit_gate.rs` is the daemon-side backstop; retire-when: never — empty-finding drop is doctrine]

- INV-review-model-blocker-grounded: **A `Blocker` from a `Model`-origin (subjective LLM) verifier MUST carry a comment (non-empty `message`) AND a location (`file`); an ungrounded model blocker is dropped before it can force a rework.** Per the #1661 `ac-verifier-grok` scar: a position-less, comment-less model opinion (`file: None`, empty `requirements`) is non-actionable — the coder can only no-op it, and the rework loop burns the budget on it (then discards the prior pass's gate-passing work). `Mechanical`-origin blockers (cargo / clippy / arch-check) are EXEMPT: their `message` is deterministic tool output that already names the site, and they legitimately carry `file: None`. The ac-verifier `SYSTEM_PROMPT` requires the model to ground every `failed` AC to a diff `file`/`line`; if every blocker is ungrounded the verifier ships rather than looping the coder.
  [enforced-by: prose-only — `drop_ungrounded_model_blockers` in `precommit_gate.rs`, applied at the ac-verifier emit path before the rework/ship verdict; the ac-verifier `SYSTEM_PROMPT` (`coder-precommit::ac_verifier`) requires `file`/`line` on every `failed` verdict; retire-when: tier0-grounded-blocker-via-typestate — when a `Model` `Blocker` without a location is unconstructable]

- INV-review-premature-abstraction-closed-loop: **The `premature_abstraction` sub-rule emits exactly one wire severity — `Blocker` — and never `Warn`; every emitted finding closes the loop to the coder, none is emitted into the void.** A `Warn` finding for this category routes to no actor: the coder harvests only `severity == "blocker"` (`collect_blocker_findings`) and the daemon does not act on warnings (INV-review-severity-blocker-triggers-rework). The structural candidate pass therefore feeds `reviewer-claude`'s prompt as internal input, not as a `ReviewFinding`; its candidate→confirm counts are an `emit_event` trace line for tuning, not a finding.
  [enforced-by: behavioural — a deterministic mechanism test (no live LLM) asserts that a confirmed `premature_abstraction` Blocker yields `EventVerdict::ReworkNeeded`, lands in `team_context.messages[].payload.findings[]`, is harvested by `collect_blocker_findings` into a `PriorFinding`, and its `requirements` text reaches the coder rework banner via `build_rework_banner`; the test also asserts no `premature_abstraction` finding is emitted at `Warn`. retire-when: tier0-severity-per-category-typestate — when category↔severity is type-encoded so a `Warn` premature_abstraction is unconstructable]

- INV-review-verb-fidelity-honest-miss-only: **Every fidelity judge raises a completeness finding ONLY for an honest miss (empty rationale); a faithful reconciliation or a real disagreement (non-empty rationale) is out of scope.** Per `agent_contract.md ## UnappliedVerb`: empty rationale signals an honest miss; non-empty rationale signals a deliberate deviation for a Captain decision. The honest-miss-only criterion is encoded in the shared equilibrium frame in `prompt.rs` composed by `build_review_prompt` + `build_self_review_prompt` + `build_self_review_retry_prompt`; see `#### Verb-fidelity rubric` above.
  [enforced-by: prose-only — shared `VERB_FIDELITY_EQUILIBRIUM_FRAME` const in `prompt.rs` consumed by all three judge-prompt builders; behavioural coverage in `tests/groups/reviewer/reviewer_prompt.rs::judge_prompts_share_verb_fidelity_rubric` which asserts (a) both reviewer and self-review prompts contain the shared frame's distinctive phrase and (b) the retired strict-literal "applied-but-incomplete" clause is absent from the reviewer prompt; retire-when: fidelity-check-typestate — when faithful-reconciliation and honest-miss are distinct outcome types that the FSM consumes structurally, the fidelity check becomes type-driven]

- INV-review-mechanical-blocker-actionable: **A `Mechanical`-origin `Blocker` handed back on rework MUST carry an identifiable failure marker — the failing check's name plus its diagnostic text (an `error`/`FAILED`/assertion line), never a byte-tail of passing output.** Two structural guarantees realize this. (1) **The acceptance report stays bounded:** the quality-mech report caps each check's captured `stdout`/`stderr` at emission (tail-trimmed, diagnostics-preserving), so the per-check parse in the reviewer-mechanical runner never starves on an over-cap report. (2) **The fallback never ships green content as a Blocker:** when the per-check parse yields nothing — unparseable report, or a report that parses green while a compound acceptance command failed outside the quality-mech checks — the runner must either surface the non-quality-mech failure explicitly (naming that the failure lies outside the parsed checks, carrying its diagnostic text from whichever captured channel it reports on — `arch-check`/graph-specs are diagnostics-first **stdout** reporters, so a blank stderr does NOT mean the failure is unidentifiable; the stdout failure segments are searched before the failure is declared marker-less) or, when no failure marker is identifiable in ANY captured channel, treat the failure as infra-shaped (`brief_retry_budget.md` INV-InfraBlockerNoBump family): an unidentifiable acceptance failure is not actionable by a coder and must not burn a budget-consuming rework round on a finding that demands a rework it cannot describe (#1774, the post-#1530 hole). **The infra-shaped classification is reserved for failures with no diff-attributable cause.** A graph-specs/arch-check reject is about the diff's own pub surface — always coder-actionable as a rework Blocker (or park-able as a spec gap per the `#1656` raise-don't-grind doctrine); classifying it infra both hides the real finding from the rework prompt and double-strikes to a terminal `acceptance_failed` whose record carries no usable motive (#1880, the brf_work_1823a scar).
  [enforced-by: pending — realized by the #1774 slice (per-check output cap in `quality-fast` `Check` emission; fallback failure-marker guard in `reviewer_mechanical_runner`) and the #1880 slice (the green-report path consults the stdout failure segments before declaring the failure marker-less); behavioural coverage pinning (a) a failing check whose output exceeds the cap still yields its `error:` lines in the Blocker, (b) a green-parsing report + non-zero compound acceptance yields a Blocker naming the outside-checks failure, (c) a marker-less capture never ships as a budget-consuming code-rework Blocker, (d) a green-parsing report whose stdout carries arch-check/graph-specs failure segments yields a coder-actionable Blocker carrying those segments, never an infra strike; retire-when: tier0-finding-content-typestate — when a Mechanical Blocker without diagnostic content is unconstructable]
