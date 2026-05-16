# Synthesis — v2-finale-fsm-collapse council

**Council:** v2-finale-fsm-collapse
**Lenses:** clean-arch, ddd-specialist, rust-systems, solid-architect, business-domain (Commandant doctrine)
**Rounds:** R1 (parallel-isolated, archaeology-reframed mid-flight) → R2 (cross-lens) → captain-synthesis
**Date:** 2026-05-10
**Captain:** Claude Opus 4.7
**Issues bundled:** #397 (collapse FSM phase enum), #487 (reattach Verifying/Reviewing/Shipping — duplicate, close), #493 (#487b reattach with role-chain re-spawn design)

---

## TL;DR

The FSM phase enum is the **unfinished step of an in-flight migration** (L.1 → 396a → 396b-{1,2,3} → E/1 → STOPPED). Council's job was archaeology, not design. Destination is documented in `specs/concepts/brief_lifecycle.md:254/374/385` and `lifecycle_driver.rs:429`. Bundling #397 + #487/#493 confirmed unanimous: reattach is a symptom of the in-process role-chain shadow that the migration deletes.

**Final architectural decisions** (citations to lens of authority in each):

| Decision | Authority |
|---|---|
| `BriefState` collapses to 4 variants: `Submitted`, `Walking { node_id, evidence, run_data, retry }`, `Shipped`, `Failed { reason }` | unanimous after rust-systems R2 conceded `Authoring` |
| `RunData` typed enum: `None`, `Coder { agent_id }`, `PrTracking { pr_number, head_sha }`, `OperatorDecision { disagreements }`, `Extension { data: serde_json::Value }` | rust-systems N2 + solid N-SOLID-4 ISP guard + business-domain N1 "no node-name variants" rule |
| `NodeId(String)` newtype | unanimous (clean-arch N1, ddd, rust-systems N6, solid N1) |
| `NodeClass(String)` newtype (NOT a Rust enum) — node-class field on `WalkConfig` | business-domain R2 critical catch on C5; prevents methodology re-entry through the back door |
| `BriefEvent::RoleDone { node_id, verdict, findings, run_data }` replaces `CoderDone`/`AcVerifierDone`/`ReviewerDone`/`ShipperDone`. Serde-bridge for legacy events at trace-stream boundary | rust-systems C4 + business-domain doctrine reading ("ONE vocabulary" = singularity not preservation); ddd's Published Language concern correctly scoped to `EventKind` wire format, not internal `BriefEvent` |
| Keep `CoderStarted`, `CoderDoneNoOp`, `CoderDisagreed`, `CaptainAccepted`, `CaptainRejected` as named variants (behavioral discriminants, not just verdicts) | rust-systems R2 + clean-arch R2 + business-domain |
| `handle(state, event, gate: &GateConfig, next_nodes: &[NodeId])` — solid-architect's ISP-tighter form refined by rust-systems | rust-systems R2 + solid N-SOLID-4 + clean-arch convergence |
| `AwaitingCaptainDecision` collapsed: brief becomes `Walking { node_id: <captain-decide-node>, run_data: RunData::OperatorDecision { disagreements } }`. Captain-decide is a topology node (Q4a) with dual reading — runtime primitive `write_decision_event(brief_id, node_id, verdict)` + topology vertex with `node_class: "operator_gated"`. v3 chat surface plugs in via the primitive without methodology coupling | business-domain R2 strengthened; ddd's Q4c rejected (4-vs-1 majority + doctrine authority); ddd's `node_id` carry absorbed by the node's own identity |
| `PhaseGates` struct DELETED. `build_phase_gates` DELETED. `post_coder_shipped` DELETED. Replaced by `WalkConfig { adjacency, node_configs }` constructed at dispatch | unanimous (clean-arch B1/B2 deletions, ddd context-map shift, rust-systems alpha+beta slicing, solid B-1/B-2/B-6 inventory) |
| In-process role-chain state in `handle_brief` (`shipped_roles`, `reworks_used`, `overrides_for`, `all_messages`) DELETED. Reattach derives the ready set from `BriefState::Walking.evidence` + topology + trace replay | unanimous after solid R2 withdrew N-SOLID-6 (found `spawner.rs:467` already trace-persists outbox messages) |
| Migration: hard cutover (Q3a) — drain in-flight, swap, accept lost-work cost | 4-vs-1 (business-domain prefers natural drain but conceded; everyone else aligned with prior council L.4 precedent) |
| Captain-doctrine update IN-SCOPE of slice (e) | business-domain unique authority — `feedback_no_tech_debt_for_speed` requires fix and fence land together |
| `brief_lifecycle.md` rewrite uses `status: draft` frontmatter until code matches headings | business-domain unique authority (architectural-control-loop §Verifiability gate) |
| Three cfdb ban rules ship in same epic | unanimous (business-domain N6, ddd, solid N7, rust-systems implicit) |

**Net code delta:** −273 LOC production, +130 LOC tests, 0 new Cargo deps.

**Bundling:** #487 closes as duplicate of #493. #493 closes automatically when #397's beta slice merges (`daemon_resume.rs::should_reattach` collapses from per-state match to a single `matches!(record.state, BriefState::Walking { .. } | BriefState::Submitted)` plus a `node_class`-keyed reattach policy).

---

## Convergence map

After R2 cross-lens reading, every contested item resolved with explicit lens authority. Nothing is being shipped on captain-only judgment.

| Item | R1 contest | R2 outcome |
|---|---|---|
| C1 — `RunData` shape | typed enum (4 lenses) vs `serde_json::Value` (ddd N5) | **Typed enum** — ddd conceded in R2 once solid's accessor-only ISP guard + business-domain's "no node-name" cfdb rule were added. Both are stronger fences than `Value`. The `Extension { data: Value }` variant absorbs ddd's "methodology-free escape hatch" concern with bounded scope. |
| C2 — `AwaitingCaptainDecision` | Q4a topology node (4 lenses) vs Q4c special-cased state with `node_id` (ddd N3) | **Q4a + dual reading**. business-domain R2 strengthened: the dual reading IS Published Language preservation — `BriefEvent::CaptainAccepted/Rejected` and the `captain decide` CLI survive unchanged; only the `BriefState::AwaitingCaptainDecision` Rust variant disappears. v3 plug-in argument load-bearing. ddd's `node_id` carry concern absorbed by the topology node's own identity. clean-arch withdrew its R1 "universal events" alternative as creating a security/correctness hole. |
| C3 — `Authoring` survival | rust-systems N3 keep vs ddd/solid/clean collapse | **Collapse** — rust-systems R2 conceded. `RunData::Coder { agent_id }` (accessed via `run_data.agent_id() -> Option<&str>`) covers the reattach `container_alive` case. Final 4-variant `BriefState`. |
| C4 — `BriefEvent` generalization | rust-systems `RoleDone` vs ddd N6 Published Language stability | **`RoleDone` with serde-bridge for legacy events**. business-domain R2 distinguishes "ONE vocabulary = singularity" (no parallel vocabularies) from preservation (frozen variant set). Wire format `EventKind::Done` is unchanged; `BriefEvent::RoleDone` is the internal FSM type. The translator at `lifecycle_ports.rs` is the boundary. ddd's concern is correctly scoped to wire format, not internal type. `CoderStarted`/`CoderDoneNoOp`/`CoderDisagreed` survive as behavioral discriminants. |
| C5 — `handle()` signature | pre-built `WalkConfig` (3 lenses) vs `&TeamTopology` direct (ddd N4) | **Pre-built `WalkConfig`** with rust-systems R2 refinement: `handle(state, event, gate: &GateConfig, next_nodes: &[NodeId])` — solid's ISP-tighter form. ddd conceded in R2: Conformist is the relationship, not the API surface. business-domain R2 catch: **if pre-built, the node-class field must be `NodeClass(String)` newtype, NOT a Rust `NodeKind` enum** — `NodeKind::Coder/AcVerifier/etc` would re-introduce methodology in Rust at one level of indirection. |
| C6 — Outbox persistence | solid N-SOLID-6 (separate Redis key) vs rust-systems/clean-arch derive-from-trace | **Derive-from-trace; no new Redis key**. Solid R2 WITHDREW N-SOLID-6 after finding `spawner.rs:467` already writes `EventKind::Message` to the trace stream before the in-process `all_messages` Vec. The outbox IS already trace-persistent. clean-arch N5 ("delete the in-process shadow, derive from trace") is the correct framing. business-domain confirmed via the PROPOSAL.md line 164 "every routed message mirrored to trace" invariant. No scope expansion. |

## Per-lens unique contributions

### clean-arch
- **Bridge inventory** (R1 archaeology): three concrete bridges named with file:line citations. Bridge 3 (`daemon_resume.rs:125-128` per-state match) is the structural symptom of the unfinished migration that #487/#493 documents.
- **`WalkerTopology` layer assignment** (R1): types in `orchestrator-types`, construction in `orchestrator-runtime` — preserves I=0.0 on the foundation crate. Same pattern as today's `PhaseGates`.
- **N5 "delete the in-process shadow, derive from trace"**: the load-bearing framing that resolved C6 once solid's investigation confirmed trace already carries outbox messages.
- **R2 update on C2**: withdrew the universal-events alternative as a security hole (any Walking brief becomes captain-acceptable) — strengthens consensus on Q4a.

### ddd-specialist
- **Vocabulary inventory** (R1 archaeology): 8 production code sites + 3 display-string match blocks where "phase" infects code. Migration-completion checklist.
- **Conformist context map**: BC-2 (Lifecycle) becomes Conformist on BC-1 (TeamTopology). `build_phase_gates` is the ACL translator that disappears.
- **Aggregate integrity on topology version pinning**: `Walking.node_id` resolves against the brief's pinned `(team_name, version)`. Cfdb rule on `fetch_team` call sites.
- **Behavioral discriminants distinction (C4)**: even within `BriefEvent` generalization, `CoderDisagreed` and `CoderDoneNoOp` are not just verdicts — they trigger different routing. Preserved as named variants.
- **R2 concessions**: clean acknowledgment of being out-voted on C1/C3/C4/C5 with explicit DDD reasoning for each concession.

### rust-systems
- **Migration sequencing alpha/beta/beta-2/gamma**: irreducible atomic core analysis. Slice c (stepping stone) skipped. Net LOC −273 production / +130 tests.
- **Type-shape archaeology** (R1): `received: BTreeMap<String, EventVerdict>` from 396b-2 IS the ancestor of `Walking.evidence`. Generalization is renaming, not new abstraction.
- **`RoleDone` vs Published Language framing**: clear separation of `EventKind` (wire format, stable) from `BriefEvent` (internal FSM type, refactorable). Translator at `lifecycle_ports.rs` is the boundary.
- **R2 concession on C3**: `RunData::Coder { agent_id }` with accessor methods covers the reattach use case better than a named `Authoring` variant. Conceded cleanly.
- **`handle()` signature refinement (C5)**: solid's tighter form (current node only) is correct; rust-systems added `next_nodes: &[NodeId]` to make next-state computation possible without full `WalkConfig`.

### solid-architect
- **10-bridge inventory** (R1 archaeology): rework targets enumerated. CCP/SRP analysis showing the in-process role-chain shadow is the SRP violation that #487/#493 manifests.
- **Accessor-only ISP guard on `RunData`** (N-SOLID-4): adopted by all lenses. No exhaustive match on `RunData` outside `lifecycle.rs::impl RunData`. Cfdb rule encodable.
- **`NodeClass`-keyed reattach policy** (N4): the design that makes `daemon_resume::should_reattach` a single match on `NodeClass`, not on state variant names.
- **R2 N-SOLID-6 withdrawal**: clean concession after finding `spawner.rs:467` already trace-persists outbox. Set the model for how a lens should withdraw a non-negotiable that turns out to be wrong: with cited evidence, no hedging.

### business-domain (agentry runtime doctrine)
- **PROPOSAL.md anchoring**: every architectural decision checked against "methodology is data, not runtime." The phase enum literally violates the anti-pattern at PROPOSAL.md:348.
- **Dual reading on captain-decide (C2)**: the load-bearing framing for v3 plug-in cleanliness. Restated and strengthened in R2 against ddd's Published Language objection.
- **`agentry-bugfix-v0` test for C3**: "does this team have an Authoring state?" decisive evidence that `Authoring` is a methodology word.
- **`NodeClass(String)` not `NodeKind` enum (R2 catch on C5)**: the synthesis-saving constraint that prevents pre-built `WalkConfig` from re-introducing methodology in Rust at one level of indirection.
- **Captain-doctrine update IN-SCOPE**: explicit doctrine ruling that the operator-doc update lands in slice (e), not as a follow-up brief. Cited `feedback_no_tech_debt_for_speed`.
- **Three cfdb ban rules as mandatory deliverables**: not optional follow-ups. The fix and the fences ship together.

---

## Final spec shape — `specs/concepts/brief_lifecycle.md` rewrite

The slice (f) spec rewrite is graph-specs-checkable: every `##` heading maps to a `pub` type in `orchestrator-types/src/lifecycle.rs`. Headings authored with `status: draft` frontmatter; flip to `status: ratified` when implementation PR opens.

```markdown
---
name: brief_lifecycle
status: draft
code_landing_pr: <to-be-set-when-beta-lands>
---

# Brief lifecycle

## Lifecycle is topology

A brief's lifecycle is the walk of its team's topology DAG from the entry node
to the terminal node. The runtime carries no opinion about which nodes exist,
what they mean, or what their fan-in policy is — those are properties of the
TeamTopology JSON. The only lifecycle states in code are Submitted, Walking,
Shipped, and Failed. Adding a new node type, a new fan-in policy, a new
operator-gated checkpoint, or a new branching shape is a JSON edit, not a Rust
change.

## BriefState

Position a brief occupies in the lifecycle FSM. Four variants total — one
entry state (`Submitted`), one mid-flight state (`Walking`), two terminals
(`Shipped`, `Failed { reason }`).

## Walking

The single non-terminal mid-flight state. Carries:
- `node_id: NodeId` — the topology node the brief is currently at.
- `evidence: BTreeMap<NodeId, EventVerdict>` — fan-in accumulator: which
  upstream roles have shipped (per topology graph).
- `run_data: RunData` — node-class-specific data (agent_id for container-bound
  nodes, pr_number/head_sha for ship-tracking nodes, disagreements for
  operator-gated nodes).
- `retry: RetryBudget` — retry counter (carries forward across rework loops).

## NodeId

String newtype identifying a topology node. Resolves against the brief's
pinned `(team_name, version)` from `Brief.topology`.

## RunData

Typed enum with five variants: `None`, `Coder { agent_id }`,
`PrTracking { pr_number, head_sha }`, `OperatorDecision { disagreements }`,
`Extension { data: serde_json::Value }`. No variant may be named after a
methodology phase (cfdb-fenced). Callers access fields via accessor methods
(`run_data.agent_id() -> Option<&str>`); exhaustive match outside the type's
own module is forbidden (cfdb-fenced ISP).

## NodeClass

String newtype declared in topology JSON per node. Common classes today:
`container_bound` (the node spawns a container; reattach checks container
liveness), `operator_gated` (the node waits for an operator-pushed event;
reattach is unconditional). New classes can be added without Rust changes.

## BriefEvent

The internal FSM event type. Translated from the trace stream's `EventKind`
by `lifecycle_ports::translate_trace_entry`. Variants:
- `CoderStarted { agent_id, started_at }` — entry-role bootstrap.
- `RoleDone { node_id, verdict, findings, run_data }` — generic role
  completion (replaces the previous role-specific Done variants).
- `CoderDoneNoOp { reason }` — empty-diff fast-path discriminant.
- `CoderDisagreed { disagreements }` — operator-gate entry discriminant.
- `CiResult`, `RebaseStarted`, `Rebased` — CI infrastructure events.
- `RetryRequested`, `AbortRequested`, `BudgetExhausted`, `PreflightSmellDetected`,
  `CaptainAccepted`, `CaptainRejected` — operator-driven and daemon-internal
  events.

The trace stream's wire format (`EventKind`) is unchanged — `BriefEvent` is
the internal FSM input type only. The translator is the Published Language
boundary.

## handle

Pure FSM transition function. Signature:

```rust
pub fn handle(
    state: &BriefState,
    event: &BriefEvent,
    gate: &GateConfig,        // current node's fan-in config
    next_nodes: &[NodeId],    // outgoing edges from current node
) -> Result<BriefState, Box<InvalidTransition>>
```

No I/O, no async, no failure-for-internal-reasons. The current node's
`GateConfig` and the list of outgoing edges are pre-computed at dispatch
time from `WalkConfig`; `handle` is a pure lookup.

## WalkConfig

Per-brief pre-computed topology walk configuration. Constructed once at
dispatch from `TeamTopology`; cached as `Arc<WalkConfig>`; threaded through
`projector_task` (same pattern as today's `Arc<PhaseGates>`). Carries:
- `adjacency: HashMap<NodeId, Vec<NodeId>>` — message graph indexed by source.
- `node_configs: HashMap<NodeId, NodeConfig>` — per-node `class: NodeClass`,
  `expected_inbound: Vec<NodeId>`, `policy: GatePolicy`.

The `class` field is `NodeClass(String)` — never a Rust enum (would
re-introduce methodology).

## Pure-projection invariant

A brief's progression at any moment is fully derivable from
`(BriefState, TeamTopology, trace stream)`. The runtime carries no per-brief
in-process state required for correctness. Operator restart at any moment
leaves every non-terminal brief recoverable. Caches OK; load-bearing
in-process state is forbidden.

## Daemon resume on boot

For every non-terminal `BriefState::Walking { node_id, run_data, .. }`:
- Look up `node_class` from the brief's pinned `TeamTopology`.
- If `node_class == "container_bound"` and `run_data.agent_id()` returns
  Some: check `podman ps` for the container; reattach if alive, mark Failed
  if dead.
- Otherwise: re-spawn the projector task; the FSM resumes from trace cursor
  and routes via `WalkConfig` adjacency.

The previous per-state-variant match in `daemon_resume.rs` (Authoring,
AwaitingCaptainDecision, _ => fail) collapses to a single
`NodeClass`-keyed policy. #487/#493 is closed by this collapse.

## Captain-mediated disagreement resolution

When a coder runner emits a `CoderDisagreed` event, the topology routes the
brief to the captain-decide node (declared in topology JSON with
`node_class: "operator_gated"`). The brief becomes
`Walking { node_id: <captain-decide-node>, run_data: RunData::OperatorDecision { disagreements }, ... }`.
The operator resolves via `captain decide accept|reject <brief_id>`, which
calls the daemon primitive `write_decision_event(brief_id, node_id, verdict)`.
The primitive writes a `CaptainAccepted` or `CaptainRejected` event addressed
to `node_id`; the FSM transitions per the captain-decide node's outgoing
edges. Topologies that do not declare a captain-decide node never enter this
state; a brief from such a topology that emits `CoderDisagreed` fails with a
clear reason ("no captain-decide node in topology, cannot park").

## Topology-only changes

(Cross-reference to docs/captain-doctrine.md "Topology-only changes (no
redeploy)" section.) Adding a node, removing a node, changing fan-in policy,
adding an operator-gate is a topology JSON edit + `orchestrator team
register` + new brief dispatch. None set `redeploy_required`. The runtime is
a generic walker; topology data IS the methodology.

```

(The above is the rewrite outline. Slice (f) authors the full prose; this synthesis defines the headings + invariants.)

---

## Mandatory deliverables (no follow-up)

These ship in the same epic as #397's beta slice. Filing them as separate issues is forbidden per `feedback_no_tech_debt_for_speed`.

### 1. Three cfdb ban rules

`.cfdb/queries/arch-ban-briefstate-variants.cypher`
> Allowed `BriefState` variants are exactly `Submitted`, `Walking`, `Shipped`, `Failed`. Any other variant fails the rule.

`.cfdb/queries/arch-ban-rundata-phase-names.cypher`
> No `RunData` variant name may match the methodology-phase deny-list: `Verifying`, `Reviewing`, `Reworking`, `Shipping`, `Watching`, `Authoring`, `AwaitingCaptainDecision`. Variant names must be data-class-typed (`PrTracking`, `OperatorDecision`, etc.).

`.cfdb/queries/arch-ban-phase-name-strings.cypher`
> No string literal in `crates/orchestrator-runtime` or `crates/orchestrator-types` may match `^(verifying|reviewing|shipping|watching|reworking|awaiting_captain_decision)$` (case-insensitive), except inside the topology JSON parser at `crates/orchestrator-types/src/team.rs`.

These three rules are the structural fence preventing future drift back to methodology-in-Rust. Per `feedback_claude_coder_biases`, prose rules degrade; structural fences hold.

### 2. `docs/captain-doctrine.md` update

A new section after "Redeploy protocol" titled **"Topology-only changes (no redeploy)"**:

> Some changes are pure topology JSON edits — adding a node, removing a node, changing fan-in policy, adding an operator-gate. These do NOT require `redeploy_required`. The operator workflow is:
> 1. Edit the topology JSON in `seed/topologies/<team>.json`.
> 2. Validate locally: `orchestrator team validate <file>`.
> 3. Dispatch the change as a brief whose verbs include UPDATE for the topology JSON.
> 4. After merge: `orchestrator seed` (NOT `captain redeploy`) — pushes the updated topology body to Redis.
> 5. New briefs dispatched after the seed use the new topology shape.
>
> The runtime is a generic walker; topology data IS the methodology. No binary change is required to alter the lifecycle shape.
>
> **Border case:** if the topology change requires a new `RunData` variant or a new `BriefEvent` variant, that IS a binary change and MUST set `redeploy_required: ["daemon"]`. New `RunData` variants are doctrinally rare (per the cfdb naming rule above) but they do happen (e.g. adding a new node-class data shape).

This is operator-facing documentation; cfdb cannot enforce its accuracy. The only enforcement is "did we ship it in the same PR as slice (e)?" — which IS the bundling.

### 3. Spec rewrite of `specs/concepts/brief_lifecycle.md`

Per the outline above. Authored with `status: draft` until beta-2 PR opens with `code_landing_pr` set; flips to `status: ratified` on beta-2 merge.

The verifiability gate (per `architectural-control-loop.md`): every `##` heading maps to a `pub` type in `orchestrator-types/src/lifecycle.rs`. The synthesis above pre-validates this — `BriefState`, `Walking`, `NodeId`, `RunData`, `NodeClass`, `BriefEvent`, `handle`, `WalkConfig` are all `pub` types or fns to be authored.

---

## Slice plan for `/to-issues`

Per rust-systems R1 + R2 sequencing analysis. This goes to `/to-issues` decomposition; not all slices need separate briefs but the dependency order is fixed.

### Slice alpha — promote gate config to topology JSON

- Extend `TeamTopology.MessageEdge` (or add `TeamTopology.gate_configs`) to carry per-edge or per-node `GatePolicy` — replaces the hardcoded `AllMustPass` in `build_phase_gates`.
- Add `node_class: NodeClass(String)` field on topology nodes. Initial values: `"container_bound"` for `coder-*` / `ac-verifier-*` / `reviewer-*` / `shipper-*` / `ci-watcher-*` nodes; `"operator_gated"` for the new captain-decide node (added to `agentry-self-host-v0.json` as part of this slice).
- Update `team_validator` to accept the new fields; topology JSON parser strict on `deny_unknown_fields`.
- Update `agentry-self-host-v0.json` and `agentry-bugfix-v0.json` to declare gate policy and node-class. `agentry-bugfix-v0` declares NO captain-decide node (its briefs cannot enter `RunData::OperatorDecision`).
- No FSM type changes. Standalone PR.

### Slice beta — the irreducible atomic core

One PR, multiple commits. Beta-1 (commit) adds new types alongside old; beta-2 (commit) deletes old + updates match sites. The PR is atomic; commits are sequential for readability.

**Beta-1 — types:**
- Add `Walking { node_id, evidence, run_data, retry }` variant to `BriefState`.
- Add `RunData` enum with 5 variants + accessor methods.
- Add `NodeId(String)` newtype + `NodeClass(String)` newtype.
- Add `WalkConfig { adjacency, node_configs }` struct + `NodeConfig { class, expected_inbound, policy }`.
- Add `BriefEvent::RoleDone { node_id, verdict, findings, run_data }` variant.
- Add `Reason::CaptainRejectedDisagreement { reason }` (already exists from F6b 449a — verify).
- Update `handle()` signature to `(state, event, gate, next_nodes)`. Old call sites still work because pre-existing `Verifying`/`Reviewing` arms can be temporarily kept (deleted in beta-2).
- Add serde-bridge for legacy `EventKind::Done + role_kind` → `BriefEvent::RoleDone` translation (preserves wire format).

**Beta-2 — deletions and match-site updates:**
- Delete `BriefState::{Authoring, Verifying, Reviewing, Reworking, Shipping, Watching, Extension, AwaitingCaptainDecision}`.
- Delete `BriefEvent::{CoderDone, AcVerifierDone, ReviewerDone, ShipperDone}`.
- Delete `PhaseGates` struct.
- Delete `lifecycle_driver::build_phase_gates`.
- Delete `lifecycle::post_coder_shipped`.
- Delete `lifecycle::role_kind`'s phase-assignment use (translator use survives).
- Delete in-process role-chain state in `daemon::handle_brief` (`shipped_roles`, `reworks_used`, `overrides_for`, `all_messages` Vec — the trace replay model takes over).
- Update `daemon_resume::should_reattach` to the `NodeClass`-keyed form.
- Update all `BriefState` exhaustive matches in `cli_abort.rs`, `cli_decide.rs`, `views.rs`, `reaper_ports.rs`.
- Update tests in `orchestrator-types/tests/lifecycle.rs` to the new shape.

This PR closes #487/#493 as a forced consequence — `daemon_resume` collapses, reattach is uniform.

### Slice gamma — spec rewrite + cfdb fences + captain-doctrine update

One PR. Lands together per the mandatory-deliverables section above.
- Rewrite `specs/concepts/brief_lifecycle.md` per the outline.
- Add the 3 cfdb ban rules.
- Add the captain-doctrine.md "Topology-only changes" section.
- Flip `brief_lifecycle.md` `status: draft` → `status: ratified` (since beta-2 has merged and types match headings).

### Migration brief — operator-mediated drain + cutover

Hard cutover. Operator-side, not a code PR.
- Captain announces "no new briefs after T".
- Captain monitors `agentry agents list` for all in-flight briefs to reach terminal.
- Captain runs `captain redeploy --target daemon` + the swap protocol from `docs/captain-doctrine.md` (with the lessons applied: `pgrep -x`, parent-shell-var token, etc.).
- Captain dispatches the next brief; it executes under the new lifecycle.

Drain window: one hour or two of zero throughput, paid once. Doctrinal cleanliness paid forever.

---

## Out-of-scope notes (forwarded to future work)

- **`BriefEvent` generalization timing.** business-domain R2 noted that `RoleDone` generalization could be sequenced AFTER beta-2 (as a follow-up brief) if synthesis wants tighter scope. Synthesis chooses **in beta-1** because the wire-format-preserving serde bridge means there's no actual scope expansion. If beta-2 review feedback suggests otherwise, splitting into a beta-3 follow-up is acceptable per `feedback_brief_sizing`.
- **`role_kind()` partial deletion** (per solid B-4 and rust-systems R2 archaeology). The phase-assignment use is deleted in beta-2; the event-translation use (mapping role-name prefix to event-variant kind for legacy events) survives in `lifecycle_ports.rs` as part of the serde bridge. Deletion of the translator use can come in a post-beta-2 brief once all in-flight legacy events have drained from production traces.
- **`NodeKind` typed enum vs `NodeClass(String)` newtype** for richer node-class semantics. business-domain R2 closed this as `NodeClass(String)` for the synthesis. If a future need arises for typed dispatch (e.g. compile-time guarantees on which node kinds support which operations), a follow-up brief can introduce `NodeKind` as an internal enum derived from `NodeClass(String)` — but only with a council deliberation specifically on whether the variants would be primitives or methodology re-entry.
- **Performance ceiling for trace replay** at high brief throughput. business-domain noted doctrine is silent on this; rust-systems estimated microseconds at agentry-self-host-v0 scale. If the ceiling is hit in production, a regenerable `agentry:brief:{id}:walking_cache` is doctrinally permitted (clean-arch + business-domain agree on cache-not-store distinction).
- **Universal events approach for captain-decide** (clean-arch's R1 alternative, withdrawn in R2). Documented for completeness — it would eliminate even the topology-node form, treating `CaptainAccepted`/`Rejected` as universal-arms-of-handle. Withdrawn because it creates a security/correctness hole (any Walking brief becomes captain-acceptable).
- **Topology version pinning rule** (ddd-specialist N1 R1). Addressable as a cfdb ban rule on `fetch_team` call sites: must use the brief's `topology.version`, not "latest". File alongside the 3 mandatory rules above as a 4th cfdb rule; doctrine permits this addition.

---

## What this council does NOT decide

- Specific Cypher syntax for the cfdb ban rules. Brief-composition work for slice gamma.
- The exact YAML/JSON schema for per-edge gate config in alpha. Brief-composition work.
- Naming for the captain-decide node in `agentry-self-host-v0.json` (e.g. `"captain-decide"` vs `"awaiting-captain-decision"` vs `"operator-gate-1"`). Operator preference; the engine is naming-agnostic.
- Test scaffolding for the new `BriefState` shape. Standard test rewrite per beta-2.
- Migration drain heuristic ("when is in-flight queue empty enough?"). Operator judgment per `docs/captain-doctrine.md`.

---

## Vertical slice candidates for `/to-issues`

Per rust-systems R2:

1. **alpha** — TopologyTopology gate-config + node-class fields; validator updates; seed file edits. ~150 LOC. HITL (operator confirms node-class assignments).
2. **beta** (one PR, two commits) — types + match-site updates + reattach simplification. ~−250 LOC production, ~+130 LOC tests. AFK.
3. **gamma** — spec rewrite + cfdb fences + captain-doctrine update. ~+200 LOC docs/specs/cypher. AFK.
4. **migration** — operator-mediated drain + cutover. Operator-side; no code PR.

Total epic: 4 issues filed via `/to-issues`. Migration is non-code so it lives as a captain-doctrine notice or a tracking issue, not a brief.

The `cap=3` parallel-slice question (whether multiple slices can be in flight simultaneously) is settled by the dependency: alpha → beta → gamma. None can be parallel. Migration is at the end. So the v2 finale is single-track, ~3-4 sequential dispatches.

---

## Council artifacts

All under `council/v2-finale-fsm-collapse/`:

- `target.md` — lens-neutral framing
- `references.md` — quick-jump index
- `clean-arch-r1.md` + `clean-arch-r2.md`
- `ddd-specialist-r1.md` + `ddd-specialist-r2.md`
- `rust-systems-r1.md` + `rust-systems-r2.md`
- `solid-architect-r1.md` + `solid-architect-r2.md`
- `business-domain-r1.md` + `business-domain-r2.md`
- `synthesis.md` (this file)

---

## Operator next step

Per `docs/architectural-control-loop.md` Step 3:

1. Audit this synthesis. If approved, the spec outline above becomes the seed for `/to-issues` decomposition.
2. `/to-issues` produces the 3-issue EPIC (alpha, beta, gamma) on the forge with the dependency tree.
3. Each AFK sub-issue dispatches as a brief through `agentry-self-host-v0` per the dogfood protocol.
4. The migration is the final captain-mediated step.

After all 4 ship: v2 is closed. v3's chat surface (#476) plugs in via the captain-decide primitive without requiring methodology coupling. The dogfood paradox is fully discharged.
