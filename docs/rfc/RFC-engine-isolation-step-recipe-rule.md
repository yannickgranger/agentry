# RFC — Engine isolation: agentry as a generic step-chaining engine (Step / Recipe / Rule)

> Status: **RATIFIED (4-lens council — independent discovery + draft-review, converged).**
> 2026-06-07. Lenses: clean-arch, solid-architect, ddd-specialist, rust-systems.
> Author: Captain. One recorded dissent (ddd, generic-`StepResult<F>`) deferred
> pragmatically with a mandatory cfdb backstop (§10 CP-Findings).
> Surface: a new `engine-core` + `engine-contracts` crate pair carved out of
> `orchestrator-types` + `orchestrator-runtime`; `step-impls`; the composition
> root `orchestratord.rs`. Spec re-homing across `runner`, `validation`,
> `review`, `recon_gate`, `registry`, `brief_lifecycle`, `brief_classification`,
> `brief_contract`.
> Motivating directive (operator, 2026-06-07): *"we chain steps; each step is a
> container, with scripts, agent or not. We don't want to edit the engine on each
> step. Business rules should belong to a registry. Agentry would only have
> generic handlers that apply the recipe."*

## §0 — The shift in one paragraph

Today a topology is data (the message graph), but the **behaviour** the graph
drives — the translator that turns a `RoleDone` into a transition, per-role
special-casing, gating, recon, precondition, disagreement parking — is **glue
code baked into the daemon**. Adding a behaviour edits the engine. This RFC
reduces agentry to a **generic step-chaining engine**: a uniform **Step**
(a container running a script and/or an agent), a **Recipe** (the chain, data),
and a **Rule** registry (data) composed over engine-provided **predicates** and
**effects**. The engine keeps only generic handlers — a step executor, a chain
walker that owns the invariants, and a rule evaluator. No domain knowledge: no
role names, no per-role branches. "agentry is a runner, not a composer" pushed
one level down — from the graph-as-data to the behaviour-as-data.

## §1 — The defect

The execution engine is not isolated. Domain knowledge of the fleet's roles is
baked into the innermost crates and the FSM:

- **`role_kind()`** (`orchestrator-types/src/lifecycle.rs:329-353`) — a hardcoded
  role-name-prefix catalog, a public export of the most-stable crate.
- **Six domain `BriefEvent` variants** (`lifecycle.rs:188`) — `CoderStarted`,
  `CoderDoneNoOp`, `CoderDisagreed`, `Captain{Accepted,Rejected,Rework}`,
  `CiResult`, `PreflightSmellDetected` — the FSM matches on these by name
  (`lifecycle.rs:418-494`, `638-647`).
- **`RunData::{Coder,PrTracking,OperatorDecision}`** (`run_data.rs:19-24`) — the
  engine's `Walking` state carries role-identity, PR-tracking, and captain-decision
  payloads, and the FSM matches on them (`lifecycle.rs:456-458, 505-507`, and the
  `advance_walker` PrTracking match at `lifecycle.rs:789`).
- **`recon_phase: bool`** on `AgentRole` (`role.rs:272`) — a coder-protocol flag
  in the shared types crate, read by the executor (`localpodman.rs:327`).
- **`Profile { coder, reviewer, ... }`** (`profile.rs:22-24`) — the fleet's role
  taxonomy as named struct fields, matched by the spawner (`spawner.rs:2094-2097`).

Adding a fleet role, a routing decision, a gate, or a precondition edits the
engine. After N features the engine accretes the fleet's vocabulary. #1623
(role-classification inversion) is the **micro-instance** of the fix: drain the
`role_kind` catalog into role *data* (`verified_anchor_kinds`) read by one
generic predicate. This RFC generalises that move to the whole engine.

## §2 — Principle and the cut

**Stays in `engine-core` (zero domain deps — `serde`, `async-trait` only):**

- the pure `handle()` FSM (`lifecycle.rs:374`), the DAG walker + `is_late_event`
  fence (`:838`), `advance_walker` (`:752`) **rewritten to forward `carry`
  opaquely** (see §5), `RetryBudget`, `GatePolicy` (AllMustPass/FailFast/Majority),
  `WalkConfig`/`NodeConfig`, the settle barrier, the `StateProjector` durability
  port + orphan-guard write, the **three generic hook-points** (§6).

**Breaks out (to `step-impls` / rules / recipe data):**

- `role_kind()`; the six domain `BriefEvent` variants; `RunData::*` domain
  variants; the translator's per-role branches (`lifecycle_ports.rs:361-373`); the
  `self_review_disagreed` / `no_op_short_circuit` sentinels; `shipper-agentry`
  literals; the recon two-pass; topology-name constants
  (`dispatch_on_landing.rs:68,72`); `DisagreementSummary` (`lifecycle.rs:127`);
  `ReconDecision` (`recon.rs:24`); the `Profile` named role fields.

The engine becomes three generic handlers — **step executor**, **chain walker**
(invariants), **rule evaluator** — and the current `BriefExecutionDriver`
god-struct dissolves into them.

## §3 — The three contracts

### Step (NEW, `engine-contracts`)

```rust
#[async_trait]
pub trait Step: Send + Sync {
    fn kind(&self) -> &'static str;
    async fn execute(&self, input: StepInput) -> EngineResult<StepResult>;
}
```

Object-safe (`Arc<dyn Step>`). The **container is the impl**: an `AgentRole` with
`model: None` is a script-step; with a model, an agent-step. The executor backend
resolves the entrypoint; `Step` never branches script-vs-agent.

`Step` is **not** `validation.md`'s `Validator` (§10 CP-StepValidator). `Validator`
stays a recipe-domain ship-gate run **out-of-process** inside the coder step's
`ship` binary; it is invisible to the engine, which sees only the coder step's
final `NodeDone`.

The `Executor` trait (today `orchestrator-runtime/src/executor.rs:21`) **moves to
`engine-contracts`** — it is domain-free (`RoleSpec` → `RunHandle`). The concrete
`LocalPodmanExecutor` stays in `orchestrator-runtime` and is injected at the
composition root.

### Recipe (= today's `TeamTopology`, data)

`TeamTopology` **is** the Recipe: steps + edges + rule-bindings + terminal +
retry. Already data; already structurally validated at register- and
dispatch-time. Its aggregate invariants (acyclicity, single terminal, ref
integrity) stay engine-owned.

### Rule library (NEW)

```rust
// engine-contracts
#[async_trait] pub trait Predicate: Send + Sync {
    fn name(&self) -> &'static str;
    async fn evaluate(&self, ctx: &RuleCtx) -> EngineResult<bool>;
}
#[async_trait] pub trait Effect: Send + Sync {
    fn name(&self) -> &'static str;
    async fn apply(&self, ctx: &mut EffectCtx) -> EngineResult<()>;
}

#[derive(Serialize, Deserialize)]              // DATA in the recipe
pub struct RuleBinding { pub phase: HookPhase, pub predicate: String, pub effects: Vec<String> }
```

Predicate/effect **names** are data in the recipe; resolved to trait objects at
load by a `RuleRegistry` that lives in **`step-impls`**, not the engine:

```rust
// step-impls
pub enum PredicateEntry { Static(&'static dyn Predicate), Shared(Arc<dyn Predicate>) }
pub struct RuleRegistry { predicates: HashMap<&'static str, PredicateEntry>, effects: ... }
```

`engine-core` holds only the `dyn Predicate`/`dyn Effect` trait defs and `RuleCtx`;
it never holds the registry, never matches on a predicate name. Stateless
predicates (`ci_green`) are `&'static`; config/IO-bearing predicates
(`test_failing_at_base { test_command }`) are `Arc`. No generic explosion — the
evaluator sees `&dyn Predicate` either way (the `validators` crate already uses
this `pub static` pattern at `impls.rs:54`).

## §4 — The result envelope (the coupling-breaker)

```rust
// engine-contracts
pub struct StepResult {
    pub node_id: NodeId,
    pub outcome: StepOutcome,            // the ONLY thing the engine routes on
    pub carry: Option<serde_json::Value>,// opaque, forward-only; engine never deserialises
    pub findings: Vec<ReviewFinding>,    // forward-only; engine-core NEVER sees it (§7)
    pub cause: Option<String>,           // recipe sub-reason; ONLY step-impls rules may read (fenced)
}
pub enum StepOutcome { Completed, ReworkNeeded, NoChange, Failed, Park, Polling } // all generic
```

The engine FSM routes on `StepOutcome` **only**. The domain `BriefEvent` variants
collapse into it:

- `CoderDoneNoOp` → `NoChange`; `CoderDisagreed` → `Park` (await-operator);
  `CiResult::Pending` → `Polling` (the self-loop is now a typed generic outcome,
  not a stringly signal); `CiResult::Success/Failed` → `Completed`/`ReworkNeeded`.
- **The captain becomes a step-impl** — an `operator-gate` node (the `operator_gated`
  `NodeClass` at `team_validator.rs:97` is the seed) — not an FSM arm.
  `RunData::OperatorDecision` is deleted from the engine.
- **CiResult and `Rebased`/PrTracking become internal to the ci-watcher step-impl**:
  the poll/rebase loop lives inside the step; the engine sees only the terminal
  `NodeDone`. `CiResult` disappears from the engine entirely.

**Critical clarification (council).** *The engine FSM never receives `cause`.* The
rule **evaluator runs in `step-impls`**; only its predicates read `cause`. "The
engine routes on cause" would re-import the domain — instead the coder step emits
`StepResult { outcome: Park, cause: "self_review_disagreed" }`, the engine parks
on the **typed** `Park`, and the recipe rule (in `step-impls`) refines on `cause`.
Today three sites string-match `"self_review_disagreed"`
(`lifecycle_ports.rs:386`, `outcome_processing.rs:105`,
`brief_execution_driver.rs:800`) — a split-brain *now*; the typed outcome + the
fence (§10 CP-Cause) close it.

## §5 — The cut, completed (the uncharted leaks)

Draft-review surfaced four items the first cut missed — all in the RFC scope:

1. **`advance_walker` (`lifecycle.rs:789`)** matches `RunData::PrTracking` **inside
   the pure FSM**. It must be rewritten to forward `carry` opaquely (always
   inherit, or a `forward_carry` edge flag) before PrTracking can be deleted.
2. **`Profile` named role fields** (`profile.rs:22-24`) — a 4th dependency-direction
   violation. Becomes `HashMap<String, ProfileRoleSection>` keyed by role kind; the
   spawner resolves by data, not by matching `profile.coder`.
3. **`spawner.rs:370`** calls `role_kind()` from the library — moving `role_kind`
   out of `orchestrator-types` does not remove this call. The spawner must receive
   the resolved profile section (composition root resolves it) or a closure.
   `spawner.rs` is in the migration scope.
4. **`DisagreementSummary` + `ReconDecision`** are named explicitly in the deletion
   scope.

## §6 — Rules: the three-phase hook surface

Rules attach at **three** generic phases (draft-review found the Intake gap):

- **`Intake`** (`BriefAccepted`) — pre-runtime, before any step. Host for
  `topology_covers(anchor_kind)` (the #1623 coverage gate becomes a rule here).
- **`BeforeNodeSpawn { node_id }`** — fires at the `compute_ready → prepare_runs`
  seam (`brief_execution_driver.rs:884-950`); **must be able to cancel dispatch**
  (effect returns `ReworkNeeded`/skip). Host for the pre-coder baseline
  (`inject_context`) and no-push-on-red (`block` — a *generic dispatch-cancel*,
  so the engine never learns what "push" means).
- **`BeforeStepComplete { node_id }`** (= NodeDone) — host for routing rules
  (`errors→coder`) and `pre-existing≠blocker`.

Hook-points are named by **lifecycle position + `node_id` string**, never by role
name. "before-coder" is human shorthand; the engine type is
`BeforeNodeSpawn { node_id }`, and the recipe binds the rule to `node_id`. The
engine fires generically; the registry decides if a rule matches.

`RuleCtx` is a **stable, frozen** engine-contracts contract (growing it later is a
rare, acknowledged engine-contracts edit — not a generic-over-associated-data
abstraction):

```rust
pub struct RuleCtx<'a> {
    pub node_id: &'a NodeId,
    pub evidence: &'a BTreeMap<NodeId, EventVerdict>,
    pub retry: &'a RetryBudget,
    pub walk_config: &'a WalkConfig,         // node classes, adjacency (domain-neutral)
    pub payload: &'a serde_json::Value,      // brief payload (domain-neutral data)
    pub workspace_path: Option<&'a Path>,
    pub base_sha: Option<&'a CommitSha>,
    pub carry: Option<&'a serde_json::Value>,// opaque
}
```

Predicates needing infra (Redis) inject it into the impl (`step-impls`), keeping
`RuleCtx` clean. **OCP guarantee:** a new predicate is a `step-impls` + a
composition-site registration — **never an `engine-core` edit**; only a *new
`RuleCtx` field* is an engine-contracts edit, hence the frozen contract.

## §7 — Crate graph

```
engine-core      (FSM, walker, handle(), GatePolicy, RetryBudget, RuleCtx-consuming
                  evaluator, hook-points)  — deps: serde, async-trait. ZERO domain.
   ↑
engine-contracts (Step, Predicate, Effect, Executor, StepResult/StepOutcome,
                  RuleCtx, EngineEvent)  — MAY dep orchestrator-types for the
                  forward-only wire types (ReviewFinding, RoleSpec, RunHandle).
   ↑
step-impls       (AgentStep, the domain predicates/effects, RuleRegistry, the
                  recipe-domain types that leave orchestrator-types) — deps
                  engine-contracts + orchestrator-types + orchestrator-infra.
   ↑
orchestrator-runtime (shrunk: daemon wiring + intake + LocalPodmanExecutor impl)
```

`orchestrator-types` **splits**: engine-domain types (`WalkConfig`, `GatePolicy`,
`EventVerdict`, clean `BriefState`) → `engine-contracts`; recipe-domain types
(`ReviewFinding`, `role_kind`, `RolePrecondition`, `ReconDecision`,
`DisagreementSummary`, domain `Reason` variants, the `Profile` role fields) →
`step-impls`. **engine-core never depends on `orchestrator-types`** — that is the
isolation payoff (a domain change recompiles `step-impls`, not the engine).
Orphan rules verified clean (every `impl Trait for T` has its `T` local to
`step-impls`). Composition root = `orchestratord.rs` (self-labelled `:40`):
`RecipeRegistry` + `RuleRegistry` injected into `daemon::run`; `role_kind` /
`topology_supports_behavior_anchor` / topology-name-constants / `registry_for` /
the `spawner.rs:370` resolution migrate here.

## §8 — Verification tier as the first recipe (zero `engine-core` edits)

| behaviour | expression |
|---|---|
| scoped compile+test floor | script-steps (`Step` impls wrapping cargo, diff-scoped) |
| bypass detector | agent-step (cheap model) |
| errors→coder | routing rule @ `BeforeStepComplete`, predicate `outcome=ReworkNeeded`, effect `route_to` |
| pre-existing≠blocker | rule over `test_failing_at_base` (the one justified new predicate) |
| pre-coder full-suite baseline | rule @ `BeforeNodeSpawn{coder}`, effect `inject_context` |
| ship-mandatory / no-push-on-red | rule @ `BeforeNodeSpawn{shipper}`, predicate `ci_green`/test, effect `block` |

All six express with **zero `engine-core` edits** — the proof the contract holds.
`test_failing_at_base` is the single new predicate impl (`step-impls`); everything
else composes existing predicates/effects as recipe data.

## §9 — Migration

Behaviour-preserving, in slices; the durable state log forces a versioned envelope.

1. **`StateRecordEnvelope`** — `serde(alias)` is **insufficient** (field rename
   `run_data`→`carry` + type change `RunData`→`Value` + no `schema` tag on
   historical records). Introduce a versioned wrapper:
   `enum StateRecordEnvelope { V1(LegacyBriefStateRecord), V2(BriefStateRecord) }`
   (`serde(tag="schema")`); reader maps V1→V2 (lifts old `run_data` JSON into
   `carry`); writer always emits V2; records with no `schema` deserialize as V1
   (custom deserializer). The Lua terminal-guard (`lifecycle_redis.rs:181`) reads
   only `state.kind` — unaffected. `daemon_resume` boot-scan uses the envelope.
2. **engine-core / engine-contracts carve-out** + `Executor`-into-contracts + the
   `advance_walker` opaque rewrite.
3. **Result envelope** — `StepOutcome` + `carry`; collapse the domain `BriefEvent`
   variants; ci-watcher poll/rebase internalised.
4. **Rule library** — `Predicate`/`Effect`/`RuleCtx`/`RuleRegistry`; the three
   hook-points; the Intake phase.
5. **Recon as step-impl-internal** — `recon_phase` migrates `orchestrator-types`
   → `step-impls`; the two-pass becomes coder-step-internal (not a rule).
6. **Disagreement park-loop slice** — the poll-loop (`outcome_processing.rs:147-188`)
   moves into the `operator-gate` step-impl; `CoderDisagreed`→`Park` rule lands.
7. **`Profile` → keyed map** + the `spawner.rs:370` resolution.
8. **Fences** (one per PR, zero existing violations): `arch-ban-review-finding-match-in-engine-contracts`,
   `arch-ban-cause-access-outside-step-impls`, `arch-ban-domain-literal-in-engine-core`.

## §10 — Contested-item ledger

- **CP-StepValidator** — `Step` ≠ `Validator`. RESOLVED (unanimous). Validator
  stays a recipe-domain ship-gate.
- **CP-Predicates** — open set of trait-object predicates in `step-impls`, not an
  engine-closed enum, not a full DSL. RESOLVED (operator-aligned). New predicate =
  composition-site edit, never `engine-core`.
- **CP-Findings** — `ReviewFinding` carried in `engine-contracts` as forward-only
  payload; `engine-core` findings-free. RESOLVED **pragmatically** with a
  **mandatory** cfdb fence `arch-ban-review-finding-match-in-engine-contracts`.
  *Recorded dissent (ddd):* generic `StepResult<F>` is architecturally cleaner
  (engine-contracts then has zero `orchestrator-types` dep). Deferred for the
  type-parameter cost across `BriefStateRecord`/ports; **no fence = reopen.**
- **CP-Cause** — typed `StepOutcome` (`Park`/`Polling`) + opaque `cause` the engine
  never reads (rule evaluator in `step-impls` does), fenced by
  `arch-ban-cause-access-outside-step-impls`. RESOLVED (ddd + rust-systems).
- **CP-RuleCtx** — a stable, frozen contract (not generic-over-associated-data);
  zero `engine-core` edits guaranteed, rare `engine-contracts` edits acknowledged.
  RESOLVED.
- **CP-Executor-home** — `Executor` trait → `engine-contracts`. RESOLVED.
- **CP-CutCompleteness** — `advance_walker` opaque rewrite, `Profile` keyed map,
  `spawner.rs` in scope, `DisagreementSummary`/`ReconDecision` named. RESOLVED.
- **CP-Hooks** — three phases (`Intake`, `BeforeNodeSpawn`, `BeforeStepComplete`),
  named by lifecycle position + `node_id`, never role name; `BeforeNodeSpawn` can
  cancel dispatch. RESOLVED.

## §11 — Homonym callouts

- `Step` (engine dispatch unit) ≠ `Validator` (`validation.md`, ship-time gate) ≠
  `Effect` (rule action).
- `Recipe` = `TeamTopology` (rename in ubiquitous language; same type).
- `AgentRole` is the Step *base spec*; its recipe-specific fields (`recon_phase`,
  `verified_anchor_kinds`, system-prompt content) are a recipe-level role
  extension, not engine-generic.
- `cause: String` (recipe sub-reason, step-impls-only) ≠ `StepOutcome` (typed
  engine routing).
- `Validator` topology-structure validation (`team_validator.rs`) ≠ the
  `validation.md` diff `Validator` — rename one (`RecipeValidator` vs `DiffValidator`).
- "before-coder/before-push" are human shorthand; the engine type is
  `BeforeNodeSpawn { node_id }` — no role name in the engine type system.

## Appendix A — evidence (file:line)

- Leak surface: `lifecycle.rs:329-353` (role_kind), `:188` (BriefEvent), `:418-494`
  + `:638-647` (FSM domain matches), `:789` (advance_walker PrTracking), `:127`
  (DisagreementSummary); `run_data.rs:19-24`; `role.rs:272` (recon_phase);
  `profile.rs:22-24` + `spawner.rs:2094-2097` + `:370` (Profile/role_kind);
  `recon.rs:24` (ReconDecision); `lifecycle_ports.rs:25,361-386` (sentinels/translator).
- Proto-contracts: `validators/src/lib.rs:84` (Validator DIP seam),
  `executor.rs:21` (Executor), `team.rs:30` (NodeClass), `lifecycle.rs:882-886`
  (GatePolicy as data), `precondition.rs:121-126` (proto-Predicate).
- Composition root: `orchestratord.rs:40`. Hook seam:
  `brief_execution_driver.rs:884-950`. Durable state: `lifecycle_redis.rs:181-215,
  327-342`; `daemon_resume.rs`.

## Appendix B — convergence ledger

- 4-lens independent discovery + 4-lens draft-review. Converged.
- The cut, the result envelope, the crate graph, rules-as-data: unanimous.
- One recorded dissent (ddd, CP-Findings) deferred with a non-negotiable fence.
- Verification tier validated as the first recipe expressing with zero
  `engine-core` edits (§8).
