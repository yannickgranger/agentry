# RFC — Role-classification inversion (draining the `role_kind` catalog out of the core)

> Status: **RATIFIED (council-unanimous + dry-run-hardened)**, 2026-06-06.
> 4-lens council (clean-arch, solid-architect, ddd-specialist, rust-systems) all
> ACCEPT; ddd's `VerificationCoverage` dissent withdrawn (AC-criteria is a
> separate precondition gate, so anchor-only C3 doesn't under-cover). Hardened
> by a 3-coder static dry-run. Author: Captain. Surface:
> `orchestrator-types`, `orchestrator-runtime` (intake, spawner, lifecycle
> translator), `seed/roles/*`, `specs/concepts/{brief_contract,registry,
> brief_classification,intake_validation}.md`.
> Motivating thread: the review-tier recast (Phase 3) cannot retire
> `behavior-anchor-verifier` as a data edit because the orchestration core
> names it.

## §1 — The defect

`orchestrator-types::lifecycle::role_kind(name) -> Option<&'static str>`
(`lifecycle.rs:329`) is a hand-maintained string catalog of the fleet's role
vocabulary, in the innermost core crate (`orchestrator-types` depends on no
role/runtime crate; everything depends on it) — a registry/composition concern
embedded in the domain core.

**Principles violated** (council-confirmed):
- **Dependency Rule** — the inner circle *knows the vocabulary* of the outer
  composition layer. Stringly-typed, so graph-specs/cfdb can't see it: a
  knowledge-level violation invisible to the existing fences.
- **SDP/SAP** — `orchestrator-types` is maximally stable (Ca=6, Ce=0, D≈0.99,
  Zone of Pain) yet holds maximally volatile content. The violation is the
  volatile **lookup function**, not value types (solid Trap-5) — the fix
  DELETES the function and adds value-type fields.
- **OCP** — bug #758 proved it: adding `behavior-anchor-verifier` required
  editing the most-stable crate.
- **SRP** — `role_kind` fuses **two distinct axes** (§2).

**Runtime symptom (#758/#773):** an unmatched role name → `None` → the
translator drops the role's completed `Done` event; the walk stalls. The
generic runner cannot process a role it does not have compiled in. *(This is
the precise failure class for CP-FETCH below: losing a **completed role's
output** — not a role-record fetch failing before any work.)*

## §2 — `role_kind` conflates TWO axes across exactly FOUR call sites

Dry-run census (complete; no consumer missed; `RoleSpec.role_kind: RoleRef` at
`role_spec.rs:79` is an **unrelated homonym field**, not a caller):

| Axis | Site | Values | What it answers |
|---|---|---|---|
| **Operational** | C1a `lifecycle_ports.rs:286` (translator, spawn) | `coder` | emit `CoderStarted` vs `RoleStarted` |
| **Operational** | C1b `lifecycle_ports.rs:361` (translator, done) | `coder`,`ci-watcher` | `CoderDisagreed`/`CoderDoneNoOp` / `CiResult` / generic `RoleDone` |
| **Operational** | C2 `spawner.rs:370`→`:2094` (profile) | `coder`,`reviewer` | which `profile.<x>.tool_packs` augments the role |
| **Verification** | C3 `intake_validation.rs:123` (intake) | `behavior-anchor-verifier` | does the topology contain a role that verifies the brief's anchor |

The **operational** axis (C1/C2) is not a verification concept; the
**verification** axis (C3) is. They must not be one field.

## §3 — Principle

Classification is role **data**; the core owns an abstract **vocabulary**
(enum), and policy reads it without naming any concrete role. Dependency
inverted: the core defines the vocabulary, role **data** provides the binding.
Retiring/swapping a role becomes a pure data edit.

## §4 — Converged + dry-run-hardened design

### Vocabulary (CP1 — resolved 3-1: `AnchorKind`, reuse)

CREATE **`AnchorKind`** — payload-free discriminant of `AssertionAnchor`
(`Cfdb | SpecConcept | Behavior`), in `orchestrator-types/src/contract.rs`
beside `AssertionAnchor`, owned by `brief_contract.md ## AnchorKind`, with
`AssertionAnchor::kind(&self) -> AnchorKind` as the **single source of truth**
(the exhaustive match forces a fourth variant in lockstep — no parallel
taxonomy can drift). Manual enum, **not** `strum` (proc-macro into the core +
graph-specs-invisible). Dry-run S1 obligations: add `use schemars::JsonSchema;`
to `contract.rs` (not currently imported), extend the `lib.rs:45` re-export,
add the `## AnchorKind` heading (graph-specs zero-tolerance).

> **Recorded dissent (ddd):** proposed registry-owned `VerificationCoverage`
> instead. Majority + dry-run resolution: C3 is *specifically* the
> anchor-coverage gate; AC-criteria/review coverage are **separate** mechanisms
> (the `requires_bundle_path: /acceptance_criteria` precondition), not this gate.
> A unified verification-coverage concept, if ever wanted, is a deliberate
> future RFC. Anchor-only C3 coverage preserves today's exact behavior.

### Verification field (settled)

EXTEND `AgentRole` (`role.rs`, after `container_redis_url`):
```rust
#[serde(default, skip_serializing_if = "Vec::is_empty")]
pub verified_anchor_kinds: Vec<crate::contract::AnchorKind>,
```
`#[serde(default)]` → all ~30 seed JSON deserialize as `[]`; field added before
any JSON carries it (struct is `deny_unknown_fields`). Spec: extend
`registry.md ## AgentRole` prose (field, not a new type → no new heading).

### Kind → required coverage (EXTEND `brief_classification`)

```rust
impl TaskShape {
    pub fn required_anchor_kinds(self) -> &'static [AnchorKind] {
        match self {
            BugFix | Feature | Migration => &[AnchorKind::Behavior],
            _ => &[],
        }
    }
}
```
**Dry-run correction:** `requires_behavior_anchor` becomes a thin derivation
(`required_anchor_kinds().contains(&Behavior)`). **`requires_contract` is NOT
anchor-derivable** (Mechanical/Portage/Sweep/Triage require a contract but no
anchor) and has 5 live callers (`captain.rs:381,826`, `brief_sequencer.rs:659,
662`) — it **stays a standalone predicate**, untouched. The v1 claim that both
collapse was wrong.

### C3 coverage check (dry-run-corrected — the critical fix)

The verification gate becomes generic and **port-mediated** (NOT raw-conn):

```rust
// IntakePort gains a method (mirrors fetch_team); forces the
// intake_validation.md ## IntakePort trait-fence (graph-specs signature
// equivalence) to update in lockstep.
trait IntakePort { /* ... */ async fn fetch_role(&mut self, name: &RoleName, version: u32) -> Result<AgentRole, _>; }

async fn topology_supports_verification(
    port: &mut dyn IntakePort,            // NOT &mut ConnectionManager (B1)
    required_kinds: &[AnchorKind],        // brief.kind.required_anchor_kinds()
    present_anchor_kinds: &[AnchorKind],  // brief.contract.assertions.iter().map(|a| a.anchor.kind()).collect()
    team: &TeamTopology,
) -> Result<(), IntakeError>
```

- **B1 (blocker, fixed):** the v1 `conn: &mut ConnectionManager` signature is
  *architecturally forbidden* — the `IntakePort` trait was introduced (#1041) to
  keep raw conns out of `validate_intake`. C3 resolves roles via a new
  `IntakePort::fetch_role` method. `fetch_role` keys on `(name, version)`, not a
  `RoleRef`; the caller passes `&r.name, r.version` per `team.roles`. (Do NOT
  copy `precondition.rs`'s raw-conn path — different access pattern.)
- **Predicate (was implicit):** for each `k` in `required_kinds` **that is also
  in `present_anchor_kinds`**, at least one resolved topology role must carry
  `k` in `verified_anchor_kinds`; else reject. (Preserves today's "requires K
  AND brief carries K → need a K-verifier".)
- **`IntakeError::TopologyMissingVerifier` ALREADY EXISTS** as `{topology:
  String}` (`intake_validation.rs:49`, with `Display` + `emit_brief_rejected`
  reason-code map). EXTEND the payload to carry `anchor_kind` (+ update both
  sites) — do NOT present as net-new.
- **CP-FETCH = fail-OPEN, backstopped + WARN-logged.** Mirrors `precondition.rs`
  and the gate's existing `fetch_team` fall-through. The REJECT target
  (topology *vacuity*) is judged from the already-fetched **team**; a transient
  single-role fetch error is not vacuity evidence and re-surfaces downstream
  (`brief_execution_driver.rs:565`) — it cannot silent-ship. (Distinct from the
  #758 completed-Done drop.)

### Placement (CP2 — resolved: core)

`AnchorKind` + `verified_anchor_kinds` in `orchestrator-types`. The volatile
**function** `role_kind` is DELETED. Per Trap-5, value types in the data crate
satisfy SDP; the violation was the function.

## §5 — The runner-restoring payoff (acceptance criterion)

Retiring `behavior-anchor-verifier` and folding its check into `reviewer-claude`
is a **pure data move**: shift `verified_anchor_kinds: ["behavior"]` from one
role JSON to the other, `just reseed`. Coverage still passes; the core never
recompiles. Role composition changes touch only data.

## §6 — In-place migration (slices; `role_kind` deleted last)

1. **S1 — coverage inversion (unblocks the recast).** `AnchorKind` +
   `AssertionAnchor::kind()` (+ `## AnchorKind` spec heading in
   `brief_contract.md` + `use schemars::JsonSchema` in `contract.rs` +
   `lib.rs:45` re-export); `AgentRole.verified_anchor_kinds` (+ extend
   `registry.md ## AgentRole` prose) + seed the verifier roles' values;
   `TaskShape::required_anchor_kinds` (keep `requires_contract` standalone); C3
   rewrite via **`IntakePort::fetch_role`** + extend
   `IntakeError::TopologyMissingVerifier` (already `{topology}`) to carry
   `anchor_kind` (+ `Display` + `emit_brief_rejected` reason-code arm).
   **Spec-prose targets (S1):** REPLACE `intake_validation.md:49-51` ("detected
   via the canonical `role_kind` classifier") → "detected via
   `AgentRole.verified_anchor_kinds` resolved through `IntakePort::fetch_role`";
   extend `## IntakePort` prose to list `fetch_role` (the heading has **no rust
   fence**, so no graph-specs signature-drift — prose only). `role_kind` still
   serves C1/C2. Behavior preserved.

   **Implementation invariants (final-round catches):**
   - *Serde wire-format (solid):* `AnchorKind`'s `#[serde(rename_all =
     "snake_case")]` names MUST equal `AssertionAnchor`'s `tag` values
     (`"cfdb"`/`"spec_concept"`/`"behavior"`) so `verified_anchor_kinds:
     ["behavior"]` in seed JSON round-trips through `AssertionAnchor::kind()`.
   - *Call-site (clean-arch):* resolve all topology roles in the **same**
     `port.fetch_team(...).await` block, then pass `&[AgentRole]` to the pure
     `topology_supports_verification` predicate; fail-open per-role (WARN, skip
     from coverage) mirrors the existing `fetch_team` fall-through.
2. **S2 — translator de-classification (C1).** Replace the two C1 `role_kind`
   calls with **node-identity + `DoneReason.cause`** (both already in scope; see
   §7-resolved): C1b's coder sub-events key on `DoneReason.cause`
   (`self_review_disagreed` / no-op), ci-watcher on a single
   `CI_WATCHER` node constant (mirroring the existing `shipper-agentry` named
   handling at `lifecycle_ports.rs:437`); C1a's `CoderStarted` keys on
   entry-node identity (the one signal to wire — `translate_spawn` has
   `is_entry_node` but needs the entry-node-role threaded). **`GateConfig` is
   NOT touched** (dry-run: it holds full role names, not kinds — a doc-comment
   correction at `lifecycle.rs:888-891,934-936`, no migration).
3. **S3 — profile packs as data (C2).** `augment_role_with_profile` already
   holds the full `AgentRole` + `Profile`; key profile injection by role
   identity / a role `tool_packs` field — no operational enum. Removes C2's
   `role_kind`.
4. **S4 — delete `role_kind` + lock the fence.** Remove the function; correct
   the stale doc comments; add the fence now expressible — a
   `.cfdb/queries/*.cypher` (or arch-check) asserting **no role-name/kind
   literal in `orchestrator-types`**.

## §7 — Contested items — RESOLVED by the dry-run

- **CP3 operational axis → DELETE it (no `lifecycle_class`).** The axis collapses
  to node-identity + `DoneReason.cause` + a `CI_WATCHER` constant — all already
  present. A `lifecycle_class` enum would re-encode what the node name already
  carries and reintroduce the SRP/OCP problem. **Corrected rationale:** the v1
  claim "C1 already rides `RunData::Coder`" is FALSE — `RunData::Coder` is the
  FSM *effect* of the translator's `role_kind` *cause* (the translator is
  stateless w.r.t. FSM state). The axis still deletes, via node identity, not
  via `RunData`. One wiring detail for S2: `translate_spawn`'s entry-node-coder
  signal (§6 S2). *(This is S2/S3 work; it does NOT block S1.)*
- **CP-FETCH → fail-OPEN, backstopped** (see §4 C3). Recorded rationale: matches
  `precondition.rs:52` + the gate's `fetch_team` fall-through; vacuity judged
  from the team; persistent failure re-surfaces downstream; ≠ the #758
  completed-Done drop.
- **CP-GATECFG → NOT a leak (solid correct).** `expected_roles` holds full role
  names (`NodeId.0`) from `node_cfg.expected_inbound`; `role_kind` is never in
  the GateConfig/decide chain; the doc comment is wrong. S2 = doc-comment fix.
- **Minor:** field name `verified_anchor_kinds` (final; avoids `verifies_brief_id`).

## §8 — Homonym callouts

- `AnchorKind` ≠ "capability" (`permits.md` tool scopes; `spawner.md` envelope).
- field ≠ `verifies` (`verifies_brief_id`, `verifier_dol_runner`).
- **No type named `RoleKind`** — "kind" already = `TaskShape` / `ValidatorPipeline`
  / serde-`tag` / the retired `role_kind` fn / **the existing `RoleSpec.role_kind:
  RoleRef` field** (a live homonym the dry-run surfaced — do not collide with it).

## Appendix A — evidence
- Leak `lifecycle.rs:329`; the 4 callers `lifecycle_ports.rs:286,361`,
  `spawner.rs:370`, `intake_validation.rs:123`.
- Predicates `kind.rs:38,65`; `requires_contract` callers `captain.rs:381,826`,
  `brief_sequencer.rs:659,662`.
- `AssertionAnchor` `contract.rs:35`; `AgentRole` `role.rs:157` (`deny_unknown_fields`).
- `IntakePort` `intake_validation.rs:266-285` (the #1041 raw-conn abstraction);
  `IntakeError::TopologyMissingVerifier` already at `:49`.
- `GateConfig` population `lifecycle.rs:774-779`, `lifecycle_driver.rs:957-961`
  (full names, not kinds); stale comments `:888-891,934-936`.
- `RunData::Coder` constructed `lifecycle.rs:424-429` (FSM, downstream of the
  translator); consumed `:478-496`.

## Appendix B — convergence + dry-run ledger
- **Final vote: UNANIMOUS ACCEPT** — clean-arch, solid, ddd (dissent withdrawn),
  rust-systems all signed off v2.
- CP1 vocabulary: **AnchorKind (reuse)** — 3-1 then unanimous after ddd withdrew.
- CP2 placement: **orchestrator-types** — unanimous (solid retracted runtime).
- CP3 operational axis: **DELETE (no enum)** — dry-run resolved; rationale corrected.
- CP4 data-driven: **unanimous**.
- C3 interface: **`IntakePort::fetch_role`, async, fail-open backstopped** —
  dry-run corrected the raw-conn blocker (B1) + the pre-existing error variant.
- CP-GATECFG: **not a leak** (doc-fix only) — dry-run settled in solid's favor.
- `requires_contract`: **stays standalone** (not anchor-derivable) — dry-run.
- census: **4 call sites, complete** — dry-run.
