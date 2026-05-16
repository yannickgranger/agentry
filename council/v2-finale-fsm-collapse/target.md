# Council target — v2 finale: collapse FSM phase enum into team-topology workflow engine

**Author:** Captain (Claude Opus 4.7), AFK session 2026-05-10
**Status:** Pre-grill briefing. NOT yet a settled design — the /grill-me step is what produces the settled design that the council then formalizes.
**Date prepared:** 2026-05-10

---

## Why bundle these three items into ONE council

The remaining v2 backlog was 3 issues:

| # | Title | What it's actually about |
|---|---|---|
| #397 | epic: collapse FSM phase enum into team-topology-driven workflow engine (Pattern 3) | Kill the FSM phase enum. Drive the lifecycle from team topology data. |
| #487 | fix(daemon): brief 471c — reattach Verifying/Reviewing/Shipping briefs (no agent_id) | Daemon swap mid-non-Authoring loses work because role-chain spawn logic is in-process state. |
| #493 | fix(daemon): brief 487b — reattach non-Authoring orphans — needs role-chain re-spawn design | Same as #487, re-filed with explicit design alternatives. (Should close #487 as duplicate.) |

**The bundling thesis:** #487/#493 is not a separate problem — it is a *symptom* of #397.

The reason role-chain re-spawn is hard today is precisely that the role chain lives as in-process Rust state ("which role do I spawn after the current role finishes?") instead of as data derivable from the team topology. Once #397 collapses the phase enum into a topology-driven DAG walker, role-chain re-spawn becomes mechanical:

- Read brief's current state from `agentry:brief:{id}:state` → carries `node_id` (the topology node we're at)
- Read team topology from `agentry:team:{name}:v{version}` → contains the full `message_graph`
- For each outgoing edge from `node_id` whose target role hasn't received its required upstream events: spawn

No in-process state to lose. No "spawn next role" logic to persist separately. The topology IS the role chain.

**Doing #487/#493 separately would force two refactors of the same code path:**
1. First, add role-chain persistence to the existing phase-enum FSM
2. Then, when #397 lands, throw all that away and re-do it as topology-driven

Bundle them. #487/#493 becomes a forced AC of #397: "after the refactor, daemon swap mid-Reviewing must reattach successfully."

---

## The v2 north star (from `docs/PROPOSAL.md`, 2026-04-23)

Verbatim from the proposal:

> **Methodology is a team, not a runtime.**
>
> v1 tried to teach Rust the meaning of "discover", "prescribe", "gate", "ship". 30,556 lines of enforcement code. 24% of the codebase. Commit cadence went 924/month → 96/month. The orchestrator ate itself.
>
> v2 does not know what "TDD" means. It does not know what "gate" means. It knows three nouns: **Brief**, **AgentRole**, **TeamTopology**.

And the anti-patterns list: **"No methodology in Rust. TeamTopology YAML or nothing."**

The current `BriefState` enum (`Verifying`, `Reviewing`, `Shipping`, `Watching`) IS methodology in Rust. It hardcodes a specific topology shape (the `agentry-self-host-v0` shape) into the type system. Different topologies (e.g., a topology with two reviewer phases, or a topology that ships before reviewing) cannot be expressed without changing the enum.

**This council is the moment v2 actually delivers on its founding promise.** Until #397 lands, v2 is a runtime that *claims* methodology-as-data but *enforces* one specific methodology in Rust types.

---

## What we already have — DON'T re-deliberate

A prior council ran 2026-05-02 on the lifecycle state machine. It's at `council/lifecycle-state-machine/`. 3 lenses (rust-systems, solid-architect, clean-arch), 2 rounds, captain synthesis. The output:

- `BriefState` enum with hardcoded phases (the very thing #397 wants to collapse)
- Trace stream as authoritative event log
- Per-brief `projector_task` that consumes trace → translates → calls `handle()` → writes state via Lua atomic
- Crash recovery: re-spawn projector_task per non-terminal brief, replay from cursor

That council EXPLICITLY scoped out workflows-as-data: synthesis line 250 says *"#182 (runner pivot) workflow definition entanglement — orthogonal. Workflows-as-data sits ABOVE the FSM; the FSM is the per-brief lifecycle layer beneath."*

**That scope choice is exactly what this new council is reopening.** The prior council's reasoning was "FSM is below, workflows are above" — a clean layering. The intervening 8 days of dogfooding have shown the layering is artificial:

- `lifecycle_driver::build_phase_gates(&team)` already reads the team topology to populate the phase's expected_roles
- The phase enum's variants (Verifying, Reviewing, Shipping) are just hardcoded *names* for slots that the topology already defines
- Adding a role-class today requires editing both the topology JSON AND the phase enum (split-brain)

The prior council's layering was correct as a *minimum-viable scaffolding* but it left the "phase enum vs topology graph" duplication that #397 calls out.

**Do not re-deliberate:** the projector pattern, trace-stream-as-authoritative, the crash-recovery model (replay from cursor), the Lua atomic write, the two-const retry budget. All of these survive the refactor.

**Do re-deliberate:** what the FSM state shape becomes when phases are topology nodes.

---

## What changed since the prior council

| Date | Event | Lesson for this council |
|---|---|---|
| 2026-05-02 | Prior lifecycle council. Hardcoded phase enum chosen as MVP. | Scaffolding worked; the phase enum's leakiness wasn't visible until dogfooding. |
| 2026-05-06 | #397 filed by user. Pattern 3 framing: "the lifecycle is described in two places". | The split-brain is now articulated. The fix shape (Walking { node_id }) is sketched. |
| 2026-05-09 | Council on `target_repo` (7-lens). Same pattern as this one — 7 lenses, parallel-isolated, cross-lens round 2, captain synthesis. | Establishes the pattern for non-trivial agentry refactors going forward. |
| 2026-05-10 | F6b 3-slice epic shipped (#449a, #449b, #449c). New variant `AwaitingCaptainDecision` added to the phase enum. | Each new state added to the enum is more debt for #397 to unwind. |
| 2026-05-10 | 471a/471b shipped (Authoring reattach). | Reattach for non-Authoring states observed broken when 449a was killed mid-Reviewing. The role-chain gap is now empirically painful. |
| 2026-05-10 | #487a shipped — narrow extension to AwaitingCaptainDecision. | Reattach is now state-by-state (Authoring + AwaitingCaptainDecision). The combinatorial cost of doing it for every state is precisely what #397 collapses. |

---

## The split-brain in code today (concrete file:line evidence)

**Phase-enum side** (`crates/orchestrator-types/src/lifecycle.rs`):
```rust
pub enum BriefState {
    Submitted,
    Authoring { agent_id, started_at, retry },
    Verifying { retry, received, expected, policy },          // expected/policy come from team topology
    Reviewing { retry, received, expected, policy },          // same
    Reworking { target, retry },
    Shipping { pr_number, head_sha, retry },
    Watching { pr_number, head_sha, retry },
    Extension { name, data, retry },
    AwaitingCaptainDecision { disagreements, retry },         // added today
    Shipped,
    Failed { reason },
}
```

**Topology-data side** (`seed/topologies/agentry-self-host-v0.json`):
```json
{
  "name": "agentry-self-host-v0", "version": 1,
  "roles": [coder, ac-verifier-claude, ac-verifier-gemini, ac-verifier-grok, reviewer-mechanical, reviewer-claude, shipper, ci-watcher],
  "message_graph": [coder→reviewer-mechanical, coder→reviewer-claude, coder→ac-verifier-claude, ...]
}
```

**Bridge code** (`crates/orchestrator-runtime/src/lifecycle_driver.rs::build_phase_gates`):
- Reads team topology
- Extracts which roles fan into "Verifying" phase (the 3 ac-verifiers)
- Extracts which roles fan into "Reviewing" phase (mechanical + claude)
- Returns `PhaseGates { verifying: ..., reviewing: ... }` keyed by hardcoded phase name

**Runtime DAG walker** (`crates/orchestrator-runtime/src/daemon.rs::handle_brief` at line 501):
- Spawns roles per topology
- Polls for outcomes per phase
- Routes per `message_graph`

So the topology JSON declares what runs and in what order. The phase enum names *labels* for stages. The bridge code mechanically maps between them. **Three places describe the same lifecycle, and they must stay in sync.**

---

## What #397 proposes (verbatim from issue body)

> Delete the phase enum. `BriefState` becomes generic over the topology:
>
> ```rust
> enum BriefState {
>     Walking {
>         evidence: BTreeMap<NodeId, EventVerdict>,
>         retry: RetryBudget,
>         run_data: RunData,  // pr_number, head_sha, etc. as topology demands
>     },
>     Shipped,
>     Failed { reason: Reason },
> }
> ```
>
> The team JSON declares per-fan-in gate policy. Runtime is a generic DAG-walker + gate evaluator. Phase names become metadata on the topology, not enum variants in code.

**Wins enumerated in the issue:**
- Single source of truth: team JSON describes the entire lifecycle
- New teams with different verifier counts / different policies / different phases — zero Rust code changes
- Aligns with `feedback_agentry_is_runner_not_composer`: agentry holds primitives, topologies are data per brief
- The split-brain between `handle_brief`'s DAG-walker and `lifecycle::handle`'s phase enum collapses into one declarative description

**#397's preliminary slicing (a-f):**
- a) Promote gate config to topology JSON (parser + validator); deprecate `PhaseGates` struct
- b) Daemon constructs gate map from team config at brief dispatch (#396 already shipped this; folded in)
- c) Generalize `BriefState::Verifying` and `Reviewing` to carry a `node_id` reference
- d) Replace phase enum with generic `Walking { node_id }`; ci-watcher and shipping handled as special node types
- e) Delete legacy phase variants
- f) Spec rewrite of `brief_lifecycle.md` — phase enum gone, generic walking state replaces

**This slicing is captain-preliminary; the council confirms or revises.**

---

## Open design questions to settle in /grill-me before the council

These are the questions a single agent (me, the captain) cannot decide unilaterally — they need operator input or council deliberation. Phrased as questions to drive a /grill-me session.

### Q1 — What survives the phase enum collapse?

The current phase enum carries phase-specific payload (e.g., `Shipping { pr_number, head_sha, retry }`). The collapsed `Walking { evidence, run_data }` would absorb these into a typed `RunData` envelope. Two design options:

- **Q1a: typed `RunData` enum** with one variant per "phase shape" (`{ pr_number, head_sha }` for Shipping/Watching nodes, `{}` for verifier nodes, etc.). Clean but reintroduces a small enum.
- **Q1b: `serde_json::Value` `RunData`** — fully data-driven, topology declares the field set per node. More flexible, less type safety.

Recommended for /grill-me: walk through what fields are actually carried today and whether (a) covers them.

### Q2 — Reattach via #397's data-driven role chain

Once the phase enum is gone, reattach for ANY state is mechanically:
1. Read `:state` → carries `node_id`
2. Read team topology
3. For each outgoing edge from `node_id`: check if target role's required upstream events are in trace; if yes, spawn

Question: does the daemon need any in-process state at all for role-chain progression, or is it pure projection from (state + topology + trace)?

If pure projection: #487/#493 is fully subsumed.
If some state is needed (e.g., per-role outbox cursors, per-brief budget tracking): need to design it as redis state, not in-process.

Recommended for /grill-me: walk through `daemon::handle_brief` (line 501) and identify any in-process state that doesn't have a redis backing.

### Q3 — Migration strategy

Cutover for an FSM refactor of this magnitude. Options:

- **Q3a: hard cutover** — drain in-flight, swap, accept the lost-work cost. Same model as the prior lifecycle council's L.4 ("cutover migration brief: drain in-flight, restart daemon under new model, verify").
- **Q3b: parallel run** — both FSMs alive briefly, new one shadows old, cut over once shadows match. More robust, more complex.
- **Q3c: per-brief opt-in** — new briefs use new FSM, old briefs finish on old FSM. Bridge layer required for the dispatch path.

Recommended for /grill-me: Q3a probably wins on simplicity, but the operator should confirm the lost-work cost is acceptable.

### Q4 — `AwaitingCaptainDecision` and other "operator-gated" states

The F6b epic added `AwaitingCaptainDecision` as a state where the brief sits indefinitely waiting for `captain decide accept|reject`. In the topology-driven model, is this:

- **Q4a: a node in the topology** — every team that can produce coder-disagreement has an explicit `awaiting-captain-decision` node, with an inbound edge from the coder and outbound edges to the next phase (on accept) and to terminal (on reject)?
- **Q4b: a special "synchronization barrier" primitive** — orthogonal to topology nodes, expressed as edge metadata ("this edge requires a captain-decide event before the target role spawns")?
- **Q4c: out of scope of #397** — keep `AwaitingCaptainDecision` as a special-cased state in the new FSM?

Recommended for /grill-me: Q4a is purest (everything is topology), but may force every team JSON to declare the captain-decide node even when disagreements are rare.

### Q5 — Lens selection for the council

Per `docs/architectural-control-loop.md`, the default 4-7 lenses are: ddd-specialist, clean-arch, rust-systems, solid, business-domain, llm-behavior, quant-trader.

Recommended for this council: **5 lenses**:

| Lens | Why |
|---|---|
| **ddd-specialist** | The bounded-context question is load-bearing — does `BriefState` belong in `orchestrator-types` once it's topology-derived, or does it belong in a topology-walker module? Ubiquitous-language check: "phase" vs "node". |
| **clean-arch** | Hexagonal layering: today the FSM is the bedrock, topology is data on top. After #397 the dependency reverses. Big enough to need clean-arch's review. |
| **rust-systems** | Type-shape decision (Q1a vs Q1b) is rust-systems' wheelhouse. Plus the migration strategy (Q3) — what's the smallest atomic refactor that doesn't require dual-FSM coexistence? |
| **solid** | OCP + ISP: does the new design make adding a new node type cheap? Does it avoid the "fat enum" problem? Plus CCP: which crate owns the new walker logic? |
| **business-domain** (agentry-specific: Commandant/runner doctrine) | The PROPOSAL.md north star. Whoever holds this lens checks every decision against "methodology is data, runtime is dumb" and `feedback_agentry_is_runner_not_composer`. |

Skip: `llm-behavior` (no prompt change in scope), `quant-trader` (no money path).

Add: nothing new — the 5 above cover it.

---

## Reference index (read in this order before the council)

1. **`docs/PROPOSAL.md`** — the v2 north star. The "ONE idea v2 is built on" section is the load-bearing reference.
2. **`council/lifecycle-state-machine/synthesis.md`** — the prior council's decisions. What survives, what gets replaced.
3. **`council/lifecycle-state-machine/grill-transcript.md`** — what the user already grilled on; don't re-walk those branches.
4. **#397 issue body** — the user's framing of the fix. The slicing (a-f) is preliminary.
5. **`docs/architectural-control-loop.md`** — the process this council follows. Lens selection rules + threshold table.
6. **`specs/concepts/runner.md`** — the #182 runner doctrine. Confirms catalogs (roles, workflows, vocabulary) are the runner's three classes; phases are not in that list.
7. **`specs/concepts/brief_lifecycle.md`** — current FSM spec. What the rewrite (#397 slice f) replaces.
8. **`specs/concepts/brief_state_stream.md`** — the storage contract. Mostly survives; the data shape changes from `state.kind` discriminator to `state.node_id` reference.
9. **`crates/orchestrator-types/src/lifecycle.rs`** — current FSM types (~600 lines). What changes shape.
10. **`crates/orchestrator-runtime/src/daemon.rs::handle_brief`** (line 501) — current runtime DAG walker. Becomes the canonical executor.
11. **`crates/orchestrator-runtime/src/lifecycle_driver.rs::build_phase_gates`** — the bridge code. Becomes obsolete.
12. **`seed/topologies/agentry-self-host-v0.json`** — the data side of the split-brain. Becomes the only side.
13. **Memory: `feedback_agentry_is_runner_not_composer.md`** — captain-doctrine north star.

---

## What this council does NOT decide

- Implementation order of slices a-f. That's `/to-issues` work after the council.
- Specific Cypher rules for the cfdb fence ("no hardcoded phase name strings"). That's brief-composition work.
- The `RetryBudget` shape — already settled by the prior lifecycle council (two-const ceiling). Carries forward unchanged.
- The trace stream / projector / Lua atomic write — settled by the prior council. Carries forward unchanged.
- Whether to use `Arc<dyn Trait>` vs generics — settled by the prior council (generics + monomorphization). Carries forward.

---

## Council mechanism (verbatim from `docs/architectural-control-loop.md` Step 2)

1. **TeamCreate, NOT parallel Agent calls.** Per `~/.claude/CLAUDE.md` §2b. The team boundary IS the lens isolation.
2. **Round 1 — parallel-isolated.** Each lens runs without seeing the others' verdicts.
3. **Round 2 — cross-lens.** Each lens reads R1 from the other lenses, addresses contested non-negotiables.
4. **Captain synthesis.** Author `synthesis.md` resolving residuals with explicit lens citations.
5. **Verifiability gate.** Every `##` heading in the synthesized spec must map to a `pub` Rust type. Every "Operational invariant" must be expressible as a cfdb Cypher rule OR explicitly labelled "prose-only".
6. **Output:** revised `specs/concepts/brief_lifecycle.md` + a list of cfdb ban rules to file alongside.

---

## After the council (rough plan, NOT yet decided)

1. `/to-issues` decomposes the synthesized spec into vertical-slice briefs.
2. The `AwaitingCaptainDecision` work just shipped (449a/b/c) becomes a forced consideration — the new FSM must absorb it cleanly.
3. The reattach work (471a/471b/487a) likely gets simpler — the new daemon_resume probably just calls the standard DAG walker on every non-terminal brief at boot, and the difference between Authoring/Verifying/etc disappears.
4. Migration brief (per Q3) drains in-flight, swaps the daemon, verifies the cutover.
5. cfdb ban rule lands forbidding hardcoded phase name strings outside the topology JSON parser.

---

## Captain's recommendation

**Bundle the three issues. Run a 5-lens council via TeamCreate. Use this target.md as the lens-neutral framing input.**

The council is large but not novel — the prior lifecycle council established the pattern, the `target_repo` council validated 7-lens at scale, and the architectural-control-loop document codifies the mechanism. The intellectual work is genuinely the design choices (Q1-Q4), not the procedural mechanics.

Once the council ratifies a `specs/concepts/brief_lifecycle.md` rewrite, `/to-issues` decomposes into slices, dispatch resumes via the dogfood protocol that just shipped 12 v2 briefs in one session.

That closes v2.

---

## Files in this council prep dir

- `target.md` (this file) — lens-neutral framing
- `references.md` — quick-jump index of files to read

(`<lens>.md` files will be authored by the council teammates during round 1.)
