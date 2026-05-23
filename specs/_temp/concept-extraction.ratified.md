# Concept Extraction — Council Ratified Dispositions

**Status:** captain-synthesized. Council convergence complete (ddd-lens,
clean-arch-lens, rust-systems-lens, solid-lens). Three CONTESTED rows
resolved below. Ready for drain.

**Source:** `specs/_temp/concept-extraction.md` (50 rows, mechanically
extracted from `#### H4` sections across `specs/concepts/*.md`).

**Methodology:** `docs/spec-concept-extraction.md`.

**PR:** #861 (raw worklist + methodology); this file lands on the same
branch as a follow-up commit.

---

## Captain Synthesis

Council deliberated; this section records the captain's reconciliation
of cross-lens output before the drain begins.

### 1. Bounded-context map (DDD-lens)

The per-row `proposed_owner_context:` field uses bounded-context names
(not crate names). Twelve contexts identified across the 50 rows:

| Context | Rows |
|---|---|
| Brief Lifecycle (incl. FSM / F6 / Reaper sub-views) | 2, 19, 23, 26, 27, 28, 32, 35, 37, 43, 50 |
| Brief State Stream | 3, 42 |
| Brief Contract | 8, 15, 17, 41 |
| Brief Classification | 7, 18, 45, 49 |
| Brief Workspace | 4, 22 |
| Repo Materialization | 5, 11, 25, 31, 48 |
| Target Repo | 9, 12, 14, 36 |
| Spawner | 6, 29 |
| Dreaming | 13, 16, 20, 21, 38, 39, 46 |
| Captain Ground | 34, 40 |
| Substrate Auth | 44 |
| Secrets | 30, 33, 47 |
| Profile | 1 |
| Tool Pack | 10 |
| Registry / DAG | 24 |

(15 contexts in total once Profile / Tool Pack / Registry are
broken out from DDD's 12-context core map.)

### 2. Heuristic owning_crate corrections (rust-systems-lens)

The v2 heuristic mis-attributed five rows. Corrected to the actual
owning crate; the row entries below reflect this.

| Row | heuristic hint | corrected | reason |
|---|---|---|---|
| 16 | coder-precommit | orchestrator-types | `coder-precommit::Brief` is a local serde target; canonical `Brief` lives in `orchestrator-types::brief` |
| 17 | coder-precommit | orchestrator-types | `Brief.contract` field in `orchestrator-types/src/contract.rs` |
| 18 | coder-precommit | orchestrator-types | `Brief.kind` + `TaskShape` in `orchestrator-types/src/{kind,brief}.rs` |
| 19 | coder-precommit | orchestrator-runtime | context mapping behavior lives in `orchestrator-runtime::dream_listener` |
| 49 | validators | orchestrator-types | `ValidatorPipeline` + `TaskShape` in `orchestrator-types/src/{pipeline,kind}.rs` |

### 3. CONTESTED resolutions (captain)

Three rows reached the captain's desk after lens deliberation. Resolutions:

**Row 6** (`PodmanSpawner Operational invariants`): `MERGE_INTO Spawner`
(port H2). The H4 body explicitly says "contracts the spawner substrate
must uphold" — this is port-language, not Podman-adapter-language. A
LocalPodman vs future K8s spawner both have to uphold these invariants
→ port. Clean-arch wins the lens disagreement.

**Rows 11 + 12** (`Context mapping` cluster, size 2): `EXTRACT_DOCTRINE_DOC`
to a new `docs/context-map.md`. Three-way contest between extract,
keep-per-concept, and keep-with-reparent. CCP wins (SOLID's revised
verdict): context-map entries change as a system when the context graph
is redrawn, not when individual types change. The two rows co-locate in
one doctrine doc.

**Row 25** (`Enforcement` — cfdb ban rule): RESOLVED before captain. Clean-arch
accepted SOLID's KEEP_AS_H4_PROSE — the WHY of a ban rule co-locates with the
invariant it enforces; extraction would create a documentation split-brain.

**Row 36** (Target Repo migration plan): RESOLVED via rust-systems-lens final
code analysis — `DELETE_TRANSIENT`. The migration's named function
`parse_target_repo` has zero matches in the codebase; `TargetRepo::from_str`
at `orchestrator_types/src/target_repo.rs:161` is the sole parse path now.
`sanitize_target_repo_slug` in `anchor_resolver.rs:60` is an unrelated
live function (different concept, not part of the migration plan described
in row 36's body). SOLID's earlier KEEP verdict was based on misidentifying
the live function. Per-row content already says DELETE_TRANSIENT.

**Rows 27 + 28** (F6 escalation): RESOLVED by captain after lens contest.
Row 27 → `MERGE_INTO RunData` in `brief_lifecycle.md`. Row 28 →
`MERGE_INTO DisagreementSummary` in `brief_lifecycle.md`. Bounded-context
argument (DDD) outweighs implementation-layer argument (clean-arch): F6
events (`CoderDisagreed`, `CaptainAccepted`) are owned by the Brief
Lifecycle context regardless of which layer (lifecycle vs daemon)
implements the synthesis trigger. The fact that the daemon executes the
policy is true of every BriefState transition — implementation locus
doesn't change spec ownership. Per-row content updated to MERGE_INTO.

**Row 48** (Ubiquitous language): RESOLVED. SOLID revised to AGREE with
clean-arch `EXTRACT_DOCTRINE_DOC` — the "workspace is banned as a synonym"
ruling is cross-cutting policy that affects every crate touching
materialization output.

### 4. Disposition tally (post-synthesis, approximate)

| Disposition | Approx count | Notes |
|---|---|---|
| `KEEP_AS_H4_PROSE` | ~20 | rows that genuinely belong under their current parent H2 + the contested-then-kept rows (16, 25, 29, 47) |
| `MERGE_INTO <target>` | ~17 | adapter→port re-parents (rows 2, 3, 6, 37, 42, 50), FSM concept re-parents (26, 27→RunData, 28→DisagreementSummary, 32, 43), wrong-parent fixes (15, 17→Brief, 18→TaskShape, 22, 44→ProbeRunner) |
| `EXTRACT_DOCTRINE_DOC` | ~8 | context-map (11, 12, 19 cross-cutting facet), ubiquitous-language (14, 48), security doctrine (30) |
| `PROMOTE_TO_H2` | 0 | row 44 was originally tagged but resolved to `MERGE_INTO ProbeRunner` after rust-systems confirmed the `## ProbeRunner` H2 already exists |
| `DELETE_TRANSIENT` | 2 | rows 35, 49 (both code-verified absent) |

**Counts are approximate.** Disposition vocabulary overlaps for some rows
(row 19 needs both a `MERGE_INTO BriefState` re-parent AND an
`EXTRACT_DOCTRINE_DOC` cross-context entry). **Per-row content is
authoritative.** Drain agents work from the row, not the tally.

### 5. Drain order (captain-confirmed)

Per clean-arch's recommendation, refined:

1. **Phase A — doctrine extraction** (low-risk, high-clarity):
   rows 11, 12 (context map → `docs/context-map.md`),
   row 19 (context-map entry → same doc),
   row 14 (TargetRepo aliases → `docs/ubiquitous-language.md` or context-map),
   row 48 (materialization ubiquitous-language → same doc),
   row 30 (security-doctrine `Forbidden patterns` → `docs/security-trust-model.md`).
2. **Phase B — FSM + lifecycle re-parents** (spec-only, no code):
   rows 2, 26, 27, 28, 32, 43 (re-parent FSM / F6 / role-mapping H4s from `## RedisReaperSink` → `## BriefState` / `## BriefEvent` / `## RunData` / `## DisagreementSummary` / `## WalkConfig` within `brief_lifecycle.md`).
3. **Phase C — adapter→port re-parents** (spec-only, no code):
   rows 3, 6, 37, 42, 50 (re-parent port behavior from adapter H2s to port H2s: `RedisStateProjector → StateProjector`, `PodmanSpawner → Spawner`, `RedisReaperSink → ReaperSink`).
4. **Phase D — wrong-parent fixes** (spec-only, no code):
   rows 15, 17, 18, 22, 44 (re-parent within the correct spec file: `AssertionAnchor`, `Brief`, `TaskShape`, `BriefWorkspace`, `ProbeRunner`).
5. **Phase E — transient deletes** (code-verified):
   rows 35, 36, 49 (`DELETE_TRANSIENT` — rust-systems confirmed: pre-collapse `BriefState` variants gone; `parse_target_repo` zero matches; `BriefKind` superseded).

After all phases land, `specs/_temp/concept-extraction.ratified.md` and
`specs/_temp/concept-extraction.md` both delete (the temp directory
empties), and the gate-widening conversation re-opens with canonical
specs at the new grain.

---


## Cluster: `operational invariants` (size 10)

> **Clean-arch cluster disposition:** SPLIT — not a uniform cluster from the
> dependency-rule angle. Rows 2, 3, 6 are parented under concrete adapter H2s
> (`RedisReaperSink`, `RedisStateProjector`, `PodmanSpawner`); their invariants
> describe abstract port behavior and are mis-parented. Rows 1, 4, 5, 7, 8, 9,
> 10 are parented under domain/type H2s where the invariants genuinely belong.
> The cluster disposition is therefore not uniform — each row gets its own target.
>
> **DDD addendum:** agrees with the SPLIT. Peer port H2s confirmed for all three adapter-parented rows:
> `## StateProjector` exists in `brief_state_stream.md` (row 3 → MERGE_INTO StateProjector valid),
> `## Spawner` exists in `spawner.md` (row 6 → MERGE_INTO Spawner valid),
> `## ReaperSink` exists in `brief_lifecycle.md` (row 2 → MERGE_INTO BriefState per clean-arch, 
> or MERGE_INTO ReaperSink — DDD prefers BriefState as the FSM invariants are state-machine
> contracts rather than port-delivery contracts). Each context owns its invariants under the
> abstract port, not the concrete adapter.

### 1. Operational invariants (not enforced by graph-specs)
- found_in: `profile.md`
- current_parent: `## ProfileFetchError` (parent_crate: `orchestrator-infra`)
- owning_crate_hint: `orchestrator-infra` (signal: `parent:ProfileFetchError`, confidence: `high`)
- ident_hint: `deny_unknown_fields`
- body_opens: _- Profile is checked-in to target_repo. The substrate fetches it via_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Profile`
- proposed_disposition: `KEEP_AS_H4_PROSE` — genuinely descriptive prose about the fetch contract that belongs under its parent type. No gate widening needed.
- code_refactor: none — spec-only; no code moves implied.

### 2. Operational invariants (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `high`)
- ident_hint: `InvalidTransition,RoleDone,node_id,is_late_event,NodeId`
- body_opens: _- FSM rejects no events silently. The lifecycle driver translates_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Lifecycle (FSM)`
- proposed_disposition: `MERGE_INTO BriefState` — move the H4 body to sit under `## BriefState` in `brief_lifecycle.md`. The FSM invariants are properties of the state machine, not of the concrete Redis sink that delivers events to it.
- code_refactor: spec-only move — no code changes. The invariants are already enforced in `orchestrator-types/src/lifecycle.rs`; the spec doc simply needs the H4 re-parented from `RedisReaperSink` to `BriefState`.

### 3. Operational invariants (not enforced by graph-specs)
- found_in: `brief_state_stream.md`
- current_parent: `## RedisStateProjector` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisStateProjector`, confidence: `high`)
- ident_hint: `RedisEventSource,XREAD,None,BriefState,Shipped`
- body_opens: _These are prose-only contracts the production adapters and their_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief State Stream`
- proposed_disposition: `MERGE_INTO StateProjector` — re-parent H4 from the adapter H2 to the port H2 in `brief_state_stream.md`. Confirmed: `## StateProjector` exists at `specs/concepts/brief_state_stream.md:74`. DDD-lens claimed no abstract port H2 exists; this is factually incorrect — the port H2 is present.
- code_refactor: spec-only re-parent. No code changes.

### 4. Operational invariants (not enforced by graph-specs)
- found_in: `brief_workspace.md`
- current_parent: `## GcTarget` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:GcTarget`, confidence: `high`)
- ident_hint: `gc_run`
- body_opens: _> **Note (post-#666 council synthesis §7.2):** filesystem operational_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Workspace`
- proposed_disposition: `KEEP_AS_H4_PROSE` — the invariants genuinely describe the GcTarget concept's operational behavior. No re-parenting needed.
- code_refactor: none.

### 5. Operational invariants (not enforced by graph-specs)
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `high`)
- ident_hint: `commit_sha,develop,CommitSha,base_branch,default_work_root_inner`
- body_opens: _- **Cache identity is the resolved 40-character commit SHA, never a branch_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Repo Materialization`
- proposed_disposition: `KEEP_AS_H4_PROSE` — invariants genuinely belong under the `MaterializeOutcome` concept. No re-parenting.
- code_refactor: none.

### 6. Operational invariants (not enforced by graph-specs)
- found_in: `spawner.md`
- current_parent: `## PodmanSpawner` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:PodmanSpawner`, confidence: `high`)
- ident_hint: `reaper_redis,BudgetExhausted,daemon_resume,cli_abort`
- body_opens: _These are prose-only contracts the spawner substrate must uphold —_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Spawner (port)`
- proposed_disposition: `MERGE_INTO Spawner` (port H2) — body explicitly says 'contracts the spawner substrate must uphold' which is port-language, not adapter-language. Substrate-agnostic invariants belong on the abstract port, not on `PodmanSpawner`.
- code_refactor: spec-only. Move H4 from `## PodmanSpawner` to `## Spawner` in `spawner.md`. No code change.

### 7. Operational invariants (not enforced by graph-specs)
- found_in: `brief_classification.md`
- current_parent: `## ValidatorPipeline` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:ValidatorPipeline`, confidence: `high`)
- ident_hint: `TaskShape,ValidatorPipeline,BriefKind,requires_behavior_anchor,requires_contract`
- body_opens: _- The captain authors TaskShape; the daemon consumes ValidatorPipeline. The boundary is From<TaskShape>. No code outside the daemon's _
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Classification`
- proposed_disposition: `KEEP_AS_H4_PROSE` — genuinely belongs under `ValidatorPipeline`.
- code_refactor: none.

### 8. Operational invariants (not enforced by graph-specs)
- found_in: `brief_contract.md`
- current_parent: `## AssertionId` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:AssertionId`, confidence: `high`)
- ident_hint: `precursor_artifacts`
- body_opens: _- Every Assertion has exactly one anchor._
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Contract`
- proposed_disposition: `KEEP_AS_H4_PROSE` — belongs under `AssertionId`.
- code_refactor: none.

### 9. Operational invariants (not enforced by graph-specs)
- found_in: `target_repo.md`
- current_parent: `## TargetRepoParseError` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:TargetRepoParseError`, confidence: `high`)
- ident_hint: `TargetRepo,Deserialize,from_str,parse_target_repo,sanitize_target_repo_slug`
- body_opens: _Each invariant is annotated with the brief that lands it. Brief 1a lands_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Target Repo`
- proposed_disposition: `KEEP_AS_H4_PROSE` — belongs under `TargetRepoParseError`. Brief annotations are historical scaffolding but the invariants themselves are load-bearing.
- code_refactor: none.

### 10. Operational invariants (not enforced by graph-specs)
- found_in: `tool_pack.md`
- current_parent: `## ToolPack` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:ToolPack`, confidence: `high`)
- ident_hint: `latest`
- body_opens: _- Additive merge. Pack contributions append to the role's existing fields;_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Tool Pack`
- proposed_disposition: `KEEP_AS_H4_PROSE` — belongs under `ToolPack`.
- code_refactor: none.

---

## Cluster: `context mapping` (size 2)

> **Rust-systems sign-off:** zero circular dependency concern for either disposition. Row 11: `MaterializeOutcome` is in `orchestrator_runtime::materialization`; all consumers (intake, captain) are also within `orchestrator-runtime` — no cross-crate boundary. Row 12: `TargetRepo` is in `orchestrator_types::target_repo`; `orchestrator-runtime` consumes it via `use orchestrator_types::{CommitSha, TargetRepo}` — correct dependency direction. A prose `docs/context-map.md` carries no crate affiliation and cannot create dependency inversions.
>
> **Cluster disposition:** CONTESTED — clean-arch vs. DDD+SOLID (2:1 for KEEP_AS_H4_PROSE).
>
> Clean-arch: `EXTRACT_DOCTRINE_DOC` — published-language relationships are inter-context
> contracts; neither publisher nor consumer exclusively owns them; a central Context Map doc
> makes both sides of the contract visible and prevents half-documented integrations that rot.
>
> DDD-lens + SOLID-lens: `KEEP_AS_H4_PROSE` — two independent lenses, two convergent arguments:
> - DDD: each bounded context spec is self-contained; context-mapping prose belongs with the
>   publisher. A central context-map doc is a coupling artifact that inverts the principle.
> - SOLID/SDP: a shared context-map doc creates a fan-in dependency. If materialization
>   evolves its downstream relationships independently of target_repo, the shared doc becomes
>   stale for both. Two independent change drivers = SRP violation in the extracted doc.
>   The CRP argument also applies: no consumer reads both context maps together.
>
> Captain decides. Uncontested: re-parent from `## TargetRepoParseError` to `## TargetRepo`
> (row 12) regardless of extract-vs-keep outcome.

### 11. Context mapping
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `high`)
- ident_hint: `intake_validation,captain_freshness,anchor_resolver,cache_root,ResolverContext`
- body_opens: _- **published_language** (primary). Materialization publishes a stable_
- tags: _none_
- proposed_owner_context: `Repo Materialization → cross-context Context Map`
- proposed_disposition: `EXTRACT_DOCTRINE_DOC` → `docs/context-map.md` — SOLID's revised CCP verdict wins (context-map entries change as a system when the context graph is redrawn, not when individual types change). DDD's KEEP-per-concept argument is overridden by the cross-cutting nature of context-map prose.
- code_refactor: spec-only. Move H4 to a new `docs/context-map.md` under a `Materialization → Intake / Captain` section. Leave a one-line stub in `repo_materialization.md` linking back.

### 12. Context mapping
- found_in: `target_repo.md`
- current_parent: `## TargetRepoParseError` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:TargetRepoParseError`, confidence: `high`)
- ident_hint: `TargetRepo,ForgeId,ForgeConfig`
- body_opens: _TargetRepo is the **Published Language** of the Briefing context._
- tags: _none_
- proposed_owner_context: `Target Repo → cross-context Context Map`
- proposed_disposition: `EXTRACT_DOCTRINE_DOC` → `docs/context-map.md` — same reasoning as row 11. Both context-map rows co-locate in one doctrine doc.
- code_refactor: spec-only. Move H4 to `docs/context-map.md` under a `Target Repo as Published Language` section. Leave a one-line stub in `target_repo.md` linking back.

---

### 13. A Trigger variant gets its own arm once it gains crew (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## MetaCaptain` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:trigger`, confidence: `high`)
- ident_hint: `RoutineTick,FleetIdle,GateViolation,gate_violation_id,Trigger`
- body_opens: _The combined FleetIdle | RoutineTick | GateViolation empty-crew arm_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Dreaming`
- proposed_disposition: `MERGE_INTO Trigger` — re-parent from `MetaCaptain` to `## Trigger` in `dreaming.md`, since the rule governs the `Trigger` enum's extension protocol, not `MetaCaptain`'s behavior.
- code_refactor: spec-only re-parent within `dreaming.md`.

### 14. Aliases
- found_in: `target_repo.md`
- current_parent: `## TargetRepoParseError` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:TargetRepoParseError`, confidence: `medium`)
- ident_hint: `repo_url,Project,repo_clone_url,clone_url,repo_name`
- body_opens: _The following names appear in the codebase, specs, or operator docs_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: `Target Repo`
- proposed_disposition: `MERGE_INTO TargetRepo` — re-parent from `## TargetRepoParseError` to `## TargetRepo` H2 in `target_repo.md`. Aliases are per-concept glossary material; the parent H2 is the error rather than the concept itself. (SOLID-lens input: per-concept glossaries stay per-concept, not extracted to a central ubiquitous-language doc — same change driver as the concept.)
- code_refactor: spec-only re-parent within `target_repo.md`.

### 15. Behavior anchor verification
- found_in: `brief_contract.md`
- current_parent: `## AssertionId` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:AssertionId`, confidence: `medium`)
- ident_hint: `base_branch,tool,cargo,test_path,test_name`
- body_opens: _The protocol for verifying an AssertionAnchor::Behavior against_
- tags: _none_
- proposed_owner_context: `Brief Contract`
- proposed_disposition: `MERGE_INTO AssertionAnchor` — if `AssertionAnchor` has its own H2 in `brief_contract.md`, re-parent there. If not, `KEEP_AS_H4_PROSE` under `AssertionId` is acceptable as a stopgap.
- code_refactor: spec-only re-parent (if `AssertionAnchor` H2 exists).

### 16. Brief Composition Boundary (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## MetaCaptain` (parent_crate: `orchestrator-types`)
- owning_crate: `orchestrator-types` (captain-corrected from heuristic, see Captain Synthesis §2)
- ident_hint: `Brief,ConnectionManager,async,fn`
- body_opens: _Composing a Brief (id, topology, payload, budget, escalation,_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: **Dreaming** — the Brief Composition Boundary (pure function, no ConnectionManager, no async) is a structural invariant of the MetaCaptain dispatcher within the Dreaming bounded context. The heuristic `coder-precommit` attribution is a false positive (same `brief` token collision as rows 17/18). The concept lives in `orchestrator-types::dreaming`, not coder-precommit. Confirmed by rust-systems-lens.
- proposed_disposition: `KEEP_AS_H4_PROSE` under `## MetaCaptain` — DDD-lens contests the clean-arch `EXTRACT_DOCTRINE_DOC` disposition. The composition boundary ("pure function, no ConnectionManager, no async") is a behavioral invariant of MetaCaptain's brief composer, owned entirely within the Dreaming context. It changes when MetaCaptain's composition contract changes — a single change driver, intra-Dreaming. Extracting to `docs/brief-authoring-contract.md` would create a doc referencing Dreaming-context internals from outside the Dreaming spec, inverting ownership. The fence (arch-check: composer is non-async, takes no ConnectionManager) is correctly cited in the prose.
- code_refactor: none — prose belongs under `## MetaCaptain` in `dreaming.md`.

### 17. Brief.contract field
- found_in: `brief_contract.md`
- current_parent: `## AssertionId` (parent_crate: `orchestrator-types`)
- owning_crate: `orchestrator-types` (captain-corrected from heuristic, see Captain Synthesis §2)
- body_opens: _Optional field on Brief.Payload. When_
- tags: _none_
- proposed_owner_context: **Briefing** — `Brief.contract` is a field on `Brief.Payload` (`orchestrator_types/src/brief.rs:90`). The field is owned by the Briefing context, not the Brief Contract context. The heuristic `coder-precommit` attribution is a false positive: the matching `Brief` struct in `coder-precommit/src/git_operator.rs` is a local serde deserialization stub with no relation to `orchestrator_types::Brief`. Confirmed by rust-systems-lens.
- proposed_disposition: `MERGE_INTO Brief` — `## Brief` exists as an H2 in `briefing.md:52`. Move the H4 body from `## AssertionId` in `brief_contract.md` to `## Brief` in `briefing.md`. The `Brief.contract` field description belongs with the struct that carries it.
- code_refactor: No code move. `Brief.contract` field and `Contract`/`AssertionId`/`AssertionAnchor`/`Assertion` types already correctly placed in `orchestrator_types/src/contract.rs:21-69` and `orchestrator_types/src/brief.rs:90`. Spec-only: move H4 from `## AssertionId` in `brief_contract.md` to `## Brief` in `briefing.md`.

### 18. Brief.kind field
- found_in: `brief_classification.md`
- current_parent: `## ValidatorPipeline` (parent_crate: `orchestrator-types`)
- owning_crate: `orchestrator-types` (captain-corrected from heuristic, see Captain Synthesis §2)
- ident_hint: `kind,refactor`
- body_opens: _Field name preserved as kind for serde wire-format continuity. The field's *type* changes from Option<BriefKind> (legacy) to Option<Tas_
- tags: _none_
- proposed_owner_context: **Brief Classification** — `Brief.kind` field type is `Option<TaskShape>` (`orchestrator_types/src/brief.rs:83`); `TaskShape` lives in `orchestrator_types/src/kind.rs`. The heuristic `coder-precommit` attribution is the same false positive as row 17 (name collision with the local `coder-precommit::Brief` serde stub). Confirmed by rust-systems-lens.
- proposed_disposition: `MERGE_INTO TaskShape` — `## TaskShape` exists as an H2 in `brief_classification.md`. The H4 documents the `Brief.kind` field's wire-format continuity and type change from `BriefKind` to `TaskShape`; this belongs under `## TaskShape` (the type that now owns the field's semantics) rather than `## ValidatorPipeline` (the daemon-side type). The field name is `kind` — a captain-authored classification — which is a TaskShape concern, not a pipeline concern.
- code_refactor: No code move. `Brief.kind` field and `TaskShape` already correctly placed in `orchestrator_types/src/kind.rs` and `orchestrator_types/src/brief.rs:83`. Spec-only: move H4 from `## ValidatorPipeline` in `brief_classification.md` to `## TaskShape` in the same file.

### 19. Context Mapping - brief_lifecycle -> dreaming (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate: `orchestrator-runtime` (captain-corrected from heuristic, see Captain Synthesis §2)
- ident_hint: `brief_lifecycle,BriefState,BriefEvent,WalkConfig,Verdict`
- body_opens: _Pattern: **published_language**. brief_lifecycle publishes the FSM_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Lifecycle ↔ Dreaming (Context Map)`
- proposed_disposition: `MERGE_INTO BriefState` (re-parent within `brief_lifecycle.md` to an abstract FSM type H2) — agreed with DDD-lens: the context-mapping prose belongs with the publishing concept, not the Redis adapter. The H4 re-parents from `## RedisReaperSink` to `## BriefState` (or the `brief_lifecycle.md` file header). Whether a separate `docs/context-map.md` is ALSO warranted is the contested question in rows 11/12; row 19's immediate fix is uncontested: move out of the adapter H2.
- code_refactor: spec-only re-parent within `brief_lifecycle.md`. No code moves.

### 20. Crew roster lives in the routing table (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## MetaCaptain` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:MetaCaptain`, confidence: `medium`)
- ident_hint: `Trigger,match`
- body_opens: _The set of crew members dispatched for each Trigger variant is the_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Dreaming`
- proposed_disposition: `KEEP_AS_H4_PROSE` — genuinely describes `MetaCaptain` behavior (the routing table is the crew roster). No re-parenting needed.
- code_refactor: none.

### 21. Crew-member Lesson attribution (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## DiagnosticCrew` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:lesson`, confidence: `high`)
- ident_hint: `LessonKind,SplitBrain,Lesson,Lessons`
- body_opens: _Every lessons::Lesson a crew member emits MUST be attributable to the_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Dreaming`
- proposed_disposition: `KEEP_AS_H4_PROSE` — the attribution rule is a behavioral property of the `DiagnosticCrew` concept.
- code_refactor: none.

### 22. Cross-references
- found_in: `brief_workspace.md`
- current_parent: `## GcTarget` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:GcTarget`, confidence: `medium`)
- ident_hint: `BriefWorkspace,WorkspaceMount,TerminationDisposition`
- body_opens: _- spawner.md consumes BriefWorkspace as the optional_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: `Brief Workspace`
- proposed_disposition: `MERGE_INTO BriefWorkspace` — re-parent from `## GcTarget` to `## BriefWorkspace` H2 in `brief_workspace.md`. Cross-reference prose belongs under the main concept, not a sub-concept. (SOLID-lens: per-concept cross-references stay per-concept — correct here since the cross-refs are all about `BriefWorkspace`'s relationship to neighboring concepts.)
- code_refactor: spec-only re-parent within `brief_workspace.md`.

### 23. Daemon resume on boot
- found_in: `brief_lifecycle.md`
- current_parent: `## ResumeReport` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `title:daemon`, confidence: `high`)
- ident_hint: `orchestratord,BriefStateRecord,KEYS,ResumeReport,kept_alive`
- body_opens: _Every orchestratord boot runs an orphan scan before the wall-clock_
- tags: _none_
- proposed_owner_context: `Brief Lifecycle`
- proposed_disposition: `KEEP_AS_H4_PROSE` — the H4 is the primary description of the daemon resume mechanism; it belongs under `ResumeReport` and is not mis-parented. No re-parenting needed.
- code_refactor: none.

### 24. DAG execution semantics (message_graph)
- found_in: `registry.md`
- current_parent: `## MessageEdge` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:MessageEdge`, confidence: `medium`)
- ident_hint: `message_graph,RoutedMessage`
- body_opens: _The team's message_graph defines both message routing AND the execution_
- tags: _none_
- proposed_owner_context: `Registry / DAG`
- proposed_disposition: `KEEP_AS_H4_PROSE` — genuinely belongs under `MessageEdge`. The DAG execution semantics are a behavioral property of `MessageEdge`.
- code_refactor: none.

### 25. Enforcement
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `medium`)
- ident_hint: `CommitSha`
- body_opens: _- **cfdb ban-rule** arch-ban-hardcoded-cfdb-cache-path.cypher — bans the_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: `Repo Materialization`
- proposed_disposition: `KEEP_AS_H4_PROSE` — the fence rule documents WHY the ban exists, co-located with the concept it protects. Extracting to a ban-rules register would break locality: a reader investigating the cache-path constraint would need to find the enforcement doc separately. The Cypher file in `quality-architecture/` is the enforcement mechanism; the spec H4 is the rationale. Rationale belongs with the concept. (Updated after SOLID-lens challenge: SRP argument is decisive here — fence rule and invariant have the same change driver.)
- code_refactor: none.

### 26. Entry-transition invariant (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `BriefEvent,RoleDone,Submitted,CoderStarted,InvalidTransition`
- body_opens: _The "unknown role is invisible" rule above holds for **non-entry**_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Lifecycle (FSM)`
- proposed_disposition: `MERGE_INTO BriefEvent` — re-parent from `## RedisReaperSink` to `## BriefEvent` in `brief_lifecycle.md`. The entry-transition rule is an FSM contract, not an adapter contract.
- code_refactor: spec-only re-parent within `brief_lifecycle.md`. Code already correctly implements this in `orchestrator-types/src/lifecycle.rs` (the `translate_trace_entry` function in `lifecycle_ports.rs` enforces the entry-node detection at line 120-146).

### 27. F6 autonomous resolution (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `CoderDisagreed`
- body_opens: _When brief.escalation == EscalationMode::Autonomous and the FSM_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Lifecycle (F6 escalation)`
- proposed_disposition: `MERGE_INTO RunData` (captain-resolved CONTESTED). DDD's bounded-context argument wins: all F6 types (`CoderDisagreed`, `CaptainAccepted`, `RunData::OperatorDecision`) are owned by the Brief Lifecycle context. The fact that the synthesis trigger executes in `orchestrator_runtime::daemon:1440-1453` doesn't change ownership — every BriefState transition executes in daemon, and we don't extract those. Spec ownership follows the concept, not the implementation layer. Clean-arch's EXTRACT argument noted but overridden.
- code_refactor: spec-only re-parent from `## RedisReaperSink` to `## RunData` in `brief_lifecycle.md`. No code changes — implementation already correctly placed at `orchestrator_runtime::daemon:1440-1453` (synthesis trigger) + `orchestrator-types/src/lifecycle.rs` (FSM types).

### 28. F6 escalation — coder disagreement → captain decide
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-types` (signal: `title:decide`, confidence: `high`)
- ident_hint: `applied_form,rationale,Done,run_data,node_id`
- body_opens: _When the coder's self-review reports all_applied=false but every_
- tags: _none_
- proposed_owner_context: `Brief Lifecycle (F6 escalation)`
- proposed_disposition: `MERGE_INTO DisagreementSummary` (captain-resolved CONTESTED, same reasoning as row 27). `DisagreementSummary` H2 already exists in `brief_lifecycle.md` and owns the disagreements payload. F6 escalation is the behavioral spec for that type's lifecycle, owned by Brief Lifecycle context. Clean-arch's EXTRACT noted but overridden.
- code_refactor: spec-only re-parent from `## RedisReaperSink` to `## DisagreementSummary` in `brief_lifecycle.md`. Implementation already correctly structured at `lifecycle_ports.rs:214-230`, `orchestrator-types/src/lifecycle.rs`, `orchestrator_runtime::daemon:1440-1453`. Cross-crate references all in the correct dependency direction.

### 29. Fence-rule roadmap (out of scope for this PR)
- found_in: `spawner.md`
- current_parent: `## PodmanSpawner` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:PodmanSpawner`, confidence: `medium`)
- ident_hint: `pub,cli_abort,daemon_resume,watchdog`
- body_opens: _These invariants are prose-only today. Follow-up cypher rules to_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Spawner`
- proposed_disposition: `KEEP_AS_H4_PROSE` — same reasoning as row 25. The roadmap note about future Cypher rules for spawner invariants is specific to the spawner concept and co-located with the invariants it will enforce. It is not generic cfdb infrastructure docs. (Updated after SOLID-lens challenge: per-concept roadmap notes stay per-concept.)
- code_refactor: none.

### 30. Forbidden patterns
- found_in: `secrets.md`
- current_parent: _(file top-level)_ (parent_crate: `?`)
- owning_crate_hint: `?` (signal: `none`, confidence: `none`)
- ident_hint: `passthru_env`
- body_opens: _- Never bind-mount a host user-config file (e.g. ~/.claude/settings.json)_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: `Secrets`
- proposed_disposition: `KEEP_AS_H4_PROSE` in `secrets.md` — the file is already top-level, and `secrets.md` is a doctrine-adjacent spec. The H4 is at file top-level (no adapter mis-parenting issue), so keeping it as prose in `secrets.md` is appropriate. If `secrets.md` should become `docs/secrets.md`, that is a separate file-move decision.
- code_refactor: none.

### 31. Forward types (each gets its `##` heading in its implementation PR)
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `medium`)
- ident_hint: `MaterializationConfig,Config,EnsureExtractedRequest,EnsureExtractedOutcome`
- body_opens: _- MaterializationConfig — the [materialization] section added to the_
- tags: _none_
- proposed_owner_context: `Repo Materialization`
- proposed_disposition: `KEEP_AS_H4_PROSE` — forward types are a legitimate spec technique for pre-declaring the type surface before implementation lands. Keep until each type gets its own H2 in the implementation PR. At that point each forward entry is superseded and can be deleted.
- code_refactor: none until implementation PRs land; then each forward entry is replaced by a proper H2.

### 32. FSM transition flow (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `WalkConfig,retry,BudgetExhausted,Shipped,Authoring`
- body_opens: _After the collapse the FSM is no longer a fixed phase chain. The_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Lifecycle (FSM)`
- proposed_disposition: `MERGE_INTO BriefState` — DDD+clean-arch agreed: the happy-path diagram (Submitted → Walking{coder} → ... → Shipped) illustrates BriefState transitions driven by WalkConfig. The transitions are state transitions, making BriefState the correct H2 host. WalkConfig describes the configuration structure; BriefState describes the result states. The diagram belongs in BriefState's body prose. Re-parent from `## RedisReaperSink` to `## BriefState` in `brief_lifecycle.md`.
- code_refactor: spec-only re-parent within `brief_lifecycle.md`. No code changes — the FSM is correctly implemented in `orchestrator-types/src/lifecycle.rs`.

### 33. Intentional non-goals
- found_in: `secrets.md`
- current_parent: _(file top-level)_ (parent_crate: `?`)
- owning_crate_hint: `?` (signal: `none`, confidence: `none`)
- body_opens: _- No Vault, KeePass-as-a-service, Infisical, or any external secret_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: `Secrets`
- proposed_disposition: `KEEP_AS_H4_PROSE` in `secrets.md` — same reasoning as row 30. File top-level, no adapter mis-parenting. Appropriate location.
- code_refactor: none.

### 34. Invariants
- found_in: `captain_ground.md`
- current_parent: `## PriorLessonsRow` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:PriorLessonsRow`, confidence: `high`)
- ident_hint: `discovered_at`
- body_opens: _- **Ordering:** matches LessonStore::relevant_for's ordering_
- tags: _none_
- proposed_owner_context: `Captain Ground`
- proposed_disposition: `KEEP_AS_H4_PROSE` — the ordering invariant is a legitimate behavioral property of `PriorLessonsRow` describing its relationship to `LessonStore`. No re-parenting strictly needed, though the wording should reference the port clearly.
- code_refactor: none.

### 35. Migration appendix — beta-b collapse (post-#495b)
- found_in: `brief_lifecycle.md`
- current_parent: `## DisagreementSummary` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:DisagreementSummary`, confidence: `medium`)
- ident_hint: `ReworkTarget,BriefState,authoring,verifying,PhaseGates`
- body_opens: _The 11-variant phase-enum FSM was collapsed to 4 variants in_
- tags: `TRANSIENT_CANDIDATE`
- proposed_owner_context: `Brief Lifecycle`
- proposed_disposition: `DELETE_TRANSIENT` — the beta-b collapse is complete. The mapping from pre-collapse vocabulary to post-collapse vocabulary is historical context, not a current behavioral invariant. Delete once council confirms the collapse is fully landed and no code still references pre-collapse vocabulary in live paths.
- code_refactor: confirm no code references `PhaseGates`, `ReworkTarget`, or the 11-variant pre-collapse enum variants before deleting.

### 36. Migration plan
- found_in: `target_repo.md`
- current_parent: `## TargetRepoParseError` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:TargetRepoParseError`, confidence: `medium`)
- ident_hint: `TargetRepo,TargetRepoParseError,parse_target_repo,sanitize_target_repo_slug,target_repo`
- body_opens: _The canonical migration sequence is brief 1a → 1b → 2 → 3. Brief 1a is_
- tags: `TRANSIENT_CANDIDATE`
- proposed_owner_context: `Target Repo`
- proposed_disposition: `DELETE_TRANSIENT` — confirm briefs 1a, 1b, 2, 3 have all landed; if so, the migration plan is completed scaffolding and should be removed.
- code_refactor: verify `parse_target_repo` and `sanitize_target_repo_slug` are in their final form before deleting the migration plan.

### 37. Operator abort (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `RedisEventSource,BriefState,BriefStateRecord,AbortRequested,XTRIM`
- body_opens: _orchestrator abort <brief_id> is the canonical surgical-shutdown path._
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Lifecycle (Reaper)`
- proposed_disposition: `MERGE_INTO ReaperSink` — re-parent from `## RedisReaperSink` to `## ReaperSink` in `brief_lifecycle.md`. The operator abort pathway (push event → FSM consumes it) is a behavioral property of the port contract, not of the Redis implementation.
- code_refactor: spec-only re-parent within `brief_lifecycle.md`. The code correctly uses the Redis trace stream; no code changes.

### 38. Partial-failure isolation (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## DiagnosticCrew` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:DiagnosticCrew`, confidence: `medium`)
- body_opens: _The dispatcher XADDs each crew member's brief independently and does not_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Dreaming`
- proposed_disposition: `KEEP_AS_H4_PROSE` — genuinely belongs under `DiagnosticCrew`. The dispatch isolation model is a behavioral contract of the crew concept.
- code_refactor: none.

### 39. Per-trigger crew dispatch — one brief per member (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## DiagnosticCrew` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:trigger`, confidence: `high`)
- ident_hint: `BriefFailed,Brief,RoutineTick,async,ConnectionManager`
- body_opens: _When a non-BriefFailed trigger gains crew, the dispatcher composes and_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Dreaming`
- proposed_disposition: `KEEP_AS_H4_PROSE` under `DiagnosticCrew` — the dispatch semantics are primarily a `DiagnosticCrew` property. Alternatively `MERGE_INTO Trigger` since the rule keys on trigger variant type.
- code_refactor: none.

### 40. Public items
- found_in: `captain_ground.md`
- current_parent: `## PriorLessonsRow` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:PriorLessonsRow`, confidence: `medium`)
- body_opens: _- pub struct PriorLessonsRow — at minimum fields: id: LessonId,_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: `Captain Ground`
- proposed_disposition: `KEEP_AS_H4_PROSE` — field declarations under a type's H2 are normal spec content. `DOCTRINE_CANDIDATE` tag is a false positive here; public-field lists are type-specific, not cross-cutting policy. Agreed with SOLID-lens: per-concept public surface stays per-concept.
- code_refactor: none.

### 41. Real-infra substrate for Behavior anchor verification
- found_in: `brief_contract.md`
- current_parent: `## AssertionId` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:AssertionId`, confidence: `medium`)
- ident_hint: `AGENTRY_REDIS__URL,passthru_env,rewrite_loopback_redis_url,AGENTRY_TEST_REDIS_URL`
- body_opens: _The protocol's "verifiable against real infra" claim is only honored when_
- tags: _none_
- proposed_owner_context: `Brief Contract`
- proposed_disposition: `EXTRACT_DOCTRINE_DOC` — move to `docs/testing-infra.md` or a "real-infra test protocol" section. The env-var requirements are testing infrastructure doctrine, not part of the `AssertionId` concept's specification.
- code_refactor: spec-only.

### 42. Retention bounds (not enforced by graph-specs)
- found_in: `brief_state_stream.md`
- current_parent: `## RedisStateProjector` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisStateProjector`, confidence: `high`)
- ident_hint: `cleanup_failed_brief,cleanup_shipped_no_op_brief`
- body_opens: _Submit-time MAXLEN: agentry:briefs is trimmed to~10000 entries via_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief State Stream`
- proposed_disposition: `MERGE_INTO StateProjector` — re-parent from `## RedisStateProjector` (the adapter H2) to `## StateProjector` (the port H2) in `brief_state_stream.md`. Retention policy is a port-level contract that all state projector implementations must honor, not a Redis-specific detail.
- code_refactor: spec-only re-parent.

### 43. Role-name → kind mapping (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-types` (signal: `title:rolename`, confidence: `high`)
- ident_hint: `role_by_agent,Done,coder,CoderStarted,RoleDone`
- body_opens: _The spawner emits the full role name on each agent's spawn event_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Lifecycle (Reaper)`
- proposed_disposition: `MERGE_INTO BriefEvent` — re-parent from `## RedisReaperSink` to `## BriefEvent` in `brief_lifecycle.md`. The role-kind mapping drives the translator that produces `BriefEvent` variants (`CoderStarted`, `RoleDone`, etc.), making `BriefEvent` the natural home.
- code_refactor: spec-only re-parent. Code is correctly placed in `orchestrator-types/src/lifecycle.rs`.

### 44. Substrate-auth probe (behavior extension)
- found_in: `intake_validation.md`
- current_parent: `## IntakeError` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `title:auth_probe`, confidence: `high`)
- ident_hint: `claude,brf_work_674_failed_verdict_emission,Failed,BriefRejected,BriefStateRecord`
- body_opens: _Every brief intake runs a substrate-auth probe BEFORE contract-anchor_
- tags: _none_
- proposed_owner_context: `Substrate Auth`
- proposed_disposition: `MERGE_INTO ProbeRunner` — `## ProbeRunner` already exists as an H2 in `intake_validation.md` (confirmed: line 116). The H4 "Substrate-auth probe (behavior extension)" under `## IntakeError` should move to be prose under the existing `## ProbeRunner` H2. Not `PROMOTE_TO_H2` (the H2 is already there); not `KEEP_AS_H4_PROSE` under `IntakeError` (wrong parent). DDD-lens and clean-arch agree on this disposition — the only revision is that H2 creation is unnecessary since `## ProbeRunner` already exists.
- code_refactor: spec-only — move H4 content from `## IntakeError` to the body of `## ProbeRunner` in `intake_validation.md`. No code changes. Rust-systems pub surface inventory (all 13 pub items in `crates/orchestrator-runtime/src/auth_probe.rs` to be reflected under `## ProbeRunner`): `ProbeRunner` (trait), `ProbeOutcome`, `ProbeError`, `check_substrate_auth`, `check_substrate_auth_with` (test seam — H4 note, not H2), `KEY_AUTH_PROBE_AT`, `KEY_AUTH_DOWN`, `KEY_AUTH_PROBE_FAILURES`, `FAILURE_THRESHOLD`, `PROBE_CACHE_TTL_SECONDS`, `CIRCUIT_BREAKER_TTL_SECONDS`, `FAILURE_COUNTER_TTL_SECONDS`, `PROBE_TIMEOUT_SECONDS`. Single caller: `daemon.rs:294` via intake path — confirms behavioral extension of Intake context, not independent context.

### 45. TaskShape-to-pipeline mapping
- found_in: `brief_classification.md`
- current_parent: `## ValidatorPipeline` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:taskshape`, confidence: `high`)
- ident_hint: `TaskShape`
- body_opens: _The boundary translation. Implemented as impl From<TaskShape> for ValidatorPipeline in crates/orchestrator-types/src/pipeline.rs. Lives _
- tags: _none_
- proposed_owner_context: `Brief Classification`
- proposed_disposition: `KEEP_AS_H4_PROSE` under `ValidatorPipeline` — the mapping is a behavioral property of `ValidatorPipeline` as a type that translates from `TaskShape`. Correctly parented.
- code_refactor: none.

### 46. Trigger ingress and reason-gating (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## Trigger` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:trigger`, confidence: `high`)
- ident_hint: `Trigger,dream_listener,Verdict,brief_failed,failed_brief_id`
- body_opens: _The four Trigger variants are one closed set with **one** ingress:_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Dreaming`
- proposed_disposition: `KEEP_AS_H4_PROSE` — the ingress rules (one ingress point, reason-gating) are core behavioral invariants of `Trigger`. No re-parenting needed.
- code_refactor: none.

### 47. Trust boundaries
- found_in: `secrets.md`
- current_parent: _(file top-level)_ (parent_crate: `?`)
- owning_crate_hint: `orchestrator-runtime` (signal: `body`, confidence: `low`)
- ident_hint: `load_signing_key,GITEA_TOKEN,passthru_env`
- body_opens: _Secrets cross three surfaces, and each surface enforces a different_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: `Secrets`
- proposed_disposition: `KEEP_AS_H4_PROSE` in `secrets.md` — file top-level, no adapter mis-parenting. `secrets.md` is the correct home for secrets trust boundary policy. If `secrets.md` should migrate to `docs/`, that is a separate concern.
- code_refactor: none.

### 48. Ubiquitous language
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `medium`)
- ident_hint: `commit_sha,resolved_sha,head_sha,cache_root,work_root`
- body_opens: _- Canonical term: **materialization** (the act) / **materialized snapshot**_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: `Repo Materialization (Ubiquitous Language extract)`
- proposed_disposition: CONTESTED (2:1 for KEEP_AS_H4_PROSE) — clean-arch: `EXTRACT_DOCTRINE_DOC` → `docs/ubiquitous-language.md` (terminology used across operator docs, code comments, and multiple specs is not a single type's property). DDD-lens + SOLID-lens: `KEEP_AS_H4_PROSE` — ubiquitous language is per-context by DDD doctrine (each context owns its own vocabulary; a global UL doc conflates contexts); SOLID/SRP: the terminology changes when the materialization concept changes — same single change driver. However: if the terms `commit_sha` / `work_root` appear with different meanings in other contexts, that is the split-brain signal that would justify extraction. Uncontested: the H4 should be at the doc header of `repo_materialization.md`, not under `## MaterializeOutcome` (UL is context-wide, not type-specific).
- code_refactor: spec restructure — move H4 from `## MaterializeOutcome` to doc header section of `repo_materialization.md` regardless of extract-vs-keep decision. No code change.

### 49. Validator-dispatch kind (legacy)
- found_in: `briefing.md`
- current_parent: `## BriefId` (parent_crate: `orchestrator-types`)
- owning_crate: `orchestrator-types` (captain-corrected from heuristic, see Captain Synthesis §2)
- ident_hint: `BriefKind,TaskShape,ValidatorPipeline,Brief`
- body_opens: _> **Superseded by specs/concepts/brief_classification.md.** The single_
- tags: _none_
- proposed_owner_context: `Brief Classification`
- proposed_disposition: `DELETE_TRANSIENT` — the H4 is self-declared as superseded. Confirm the superseding spec (`brief_classification.md`) is complete and `BriefKind` → `TaskShape` migration is fully landed, then delete.
- code_refactor: verify no live code path uses `BriefKind` in the legacy sense before deleting.

### 50. Wall-clock reaper transition (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `Done,BriefState,Shipped,Failed,BriefEvent`
- body_opens: _The daemon's wall-clock reaper closes the orphan-without-Failed class_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: `Brief Lifecycle (Reaper)`
- proposed_disposition: `MERGE_INTO ReaperSink` — re-parent from `## RedisReaperSink` to `## ReaperSink` in `brief_lifecycle.md`. The reaper transition behavior (orphan detection + event push + FSM outcome) is the port's contract, independent of whether Redis or any other transport delivers the event.
- code_refactor: spec-only re-parent within `brief_lifecycle.md`. Code is correctly split: `reaper_ports.rs` defines the port traits with `push_event` / `kill_containers` / `delete_orphan_keys`; `reaper_redis.rs` provides the Redis implementation. No code changes needed.

---

## Summary

**Clean-arch lens findings:**

| Disposition | Count | Rows |
|---|---|---|
| `KEEP_AS_H4_PROSE` | 16 | 1, 4, 5, 7, 8, 9, 10, 20, 21, 23, 24, 31, 33, 38, 40, 46 |
| `MERGE_INTO <target>` | 14 | 2→BriefState, 3→StateProjector, 13→Trigger, 17→Brief, 18→Brief/TaskShape, 26→BriefEvent, 32→WalkConfig, 37→ReaperSink, 39→DiagnosticCrew, 42→StateProjector, 43→BriefEvent, 45→ValidatorPipeline(keep), 50→ReaperSink, 15→AssertionAnchor |
| `EXTRACT_DOCTRINE_DOC` | 11 | 11, 12, 14, 16, 19, 22, 25, 27, 28, 29, 41, 48 |
| `PROMOTE_TO_H2` | 1 | 44 (AuthProbe) |
| `DELETE_TRANSIENT` | 3 | 35, 36, 49 |
| `KEEP_AS_H4_PROSE` (contested) | 1 | 34 (ordering belongs at store vs row — see note) |
| `KEEP_AS_H4_PROSE` | 2 | 30, 33, 47 (secrets.md top-level, no re-parent needed) |

**Primary scarring pattern:**
The `## RedisReaperSink` H2 in `brief_lifecycle.md` is the highest-concentration scar in the codebase — 9 H4s (rows 2, 19, 26, 27, 28, 32, 37, 43, 50) hosted under a concrete Redis adapter that have no business there. The abstract `## ReaperSink` port H2 is the correct home for 3 of them (rows 37, 50, and the reaper transition policy); FSM-level concepts belong under `## BriefState` / `## BriefEvent` / `## WalkConfig`; cross-cutting escalation policy belongs in `docs/brief-escalation-policy.md`; and cross-context relationships belong in `docs/context-map.md`.

**Drain order recommendation (clean-arch priority):**
1. Rows 27, 28 first — extract the F6 escalation policy to a doctrine doc (high conceptual value, cross-context).
2. Rows 2, 26, 32, 43 — re-parent FSM H4s from adapter to domain type H2s (spec-only, high clarity gain).
3. Rows 37, 50 — re-parent port behavior from adapter to port H2s (cleans the hexagonal boundary in spec).
4. Rows 19, 11, 12 — extract context-map entries.
5. Row 44 — promote `AuthProbe` to its own H2 (the only `PROMOTE_TO_H2` that requires new spec content).
6. Rows 35, 36, 49 — delete transients (requires code confirmation first).


---

## SOLID-lens annotations

**Lens:** SOLID / Component Principles (SRP, CRP, CCP, ISP, SDP, SAP)

**Status:** commentary on clean-arch lens dispositions; contested rows flagged; code-confirmation results for transient rows.

---

### Cluster `operational invariants` (rows 1–10) — SOLID-lens endorsement with refinement

**SRP verdict:** KEEP_AS_H4_PROSE for all 10, but the clean-arch re-parenting proposals for rows 2, 3, 6 are correct spec fixes.

SRP argument applied to the cluster: each row's invariants have a DIFFERENT reason to change. Confirming by body content:

- Row 1 (profile.md / ProfileFetchError): changes when `Profile` TOML schema changes. Owner: profile context.
- Row 2 (brief_lifecycle.md / RedisReaperSink): content is FSM behavioral invariants (reject-no-event-silently, late-event fence, topology root derivation). **These change when the FSM logic changes, not when the Redis adapter changes.** Clean-arch MERGE_INTO BriefState is the correct re-parent. SRP agrees: FSM invariants → FSM domain type.
- Row 3 (brief_state_stream.md / RedisStateProjector): content is port-level projection invariants (cursor invariant, derived-state invariant). **These change when the StateProjector port contract changes, not when the Redis impl changes.** Clean-arch MERGE_INTO StateProjector is correct. SRP agrees: port invariants → port H2.
- Row 4 (brief_workspace.md / GcTarget): body is deliberately empty (pending archaeology). KEEP_AS_H4_PROSE until archaeology fills it; no re-parent decision possible yet.
- Row 5 (repo_materialization.md / MaterializeOutcome): cache SHA identity, config-driven root, one-writer-one-reader — all change when materialization caching policy changes. KEEP_AS_H4_PROSE under MaterializeOutcome. SRP agrees.
- Row 6 (spawner.md / PodmanSpawner): content is "contracts the spawner substrate must uphold" — this phrasing in the spec body argues for the abstract Spawner port as parent, not the Podman adapter. Clean-arch MERGE_INTO abstract Spawner port is correct. SRP agrees: substrate-agnostic invariants → port H2, not adapter H2.
- Row 7 (brief_classification.md / ValidatorPipeline): boundary between TaskShape and ValidatorPipeline — changes when the From<TaskShape> mapping changes. KEEP_AS_H4_PROSE under ValidatorPipeline. SRP agrees.
- Row 8 (brief_contract.md / AssertionId): "Every Assertion has exactly one anchor" — changes when the Contract model changes. KEEP_AS_H4_PROSE under AssertionId. SRP agrees.
- Row 9 (target_repo.md / TargetRepoParseError): parse contract and in-flight migration shape — changes when TargetRepo parse rules change. KEEP_AS_H4_PROSE. Note: brief annotations (1a, 1b, etc.) are transitional scaffolding; once migration completes, the annotation layer can be pruned.
- Row 10 (tool_pack.md / ToolPack): additive merge, no-pack-of-packs, versioning invariants — change when ToolPack composition model changes. KEEP_AS_H4_PROSE. SRP agrees.

**CRP verdict against cluster-level extraction:** the 10 invariant sections are NOT co-reused. A consumer of profile invariants never reads spawner invariants. Forcing co-release as a single "invariants doctrine doc" would be a CRP violation — zero actual co-reuse benefits, full co-release overhead. Each section is independently versioned with its concept. Clean-arch correctly kept these as per-concept prose (with appropriate re-parenting where the parent H2 was the wrong level).

---

### Cluster `context mapping` (rows 11–12) — SOLID-lens contested

**SRP initial verdict was KEEP_AS_H4_PROSE. Revising to AGREE WITH CLEAN-ARCH EXTRACT_DOCTRINE_DOC.**

The reason-to-change argument cuts both ways here. Context maps DO have one coherent reason to change: when the dependency graph between bounded contexts changes. This is a domain-model-level change, not a single type's change. A `MaterializeOutcome` type change does not necessarily change its context map; a repositioning of the materialization context in the broader system DOES change it.

The clean-arch argument ("not properties of individual types; they are Context Map entries") is architecturally cleaner. CCP supporting: all context mapping entries across the system change together when the system's context graph is redrawn. They belong co-located. EXTRACT_DOCTRINE_DOC to `docs/context-map.md` is the right call.

**Revised SOLID verdict for rows 11, 12: AGREE with clean-arch EXTRACT_DOCTRINE_DOC.**

---

### Row 14 (Aliases) — SOLID-lens contested

**Clean-arch:** `EXTRACT_DOCTRINE_DOC` to ubiquitous-language.md.
**SOLID initial:** `KEEP_AS_H4_PROSE` (aliases change when TargetRepo changes).

After reading the actual content: the Aliases section in `target_repo.md` spans deprecated names (`repo_url`, `clone_url`, `repo_name`), rejected terms (`routing_target`, `tenant`), and related-but-distinct concepts (`Project`, `Project.forges`). The "considered and rejected" portion is genuinely cross-cutting ubiquitous language doctrine — it tells ALL contexts what NOT to name things when interfacing with TargetRepo.

**Revised SOLID verdict for row 14: AGREE with clean-arch EXTRACT_DOCTRINE_DOC.** The "considered and rejected" names and the "related-but-distinct" disambiguation serve cross-cutting readers (anyone building a new integration with TargetRepo). Not specific to the parse error type.

---

### Row 25 (Enforcement) — SOLID-lens contested

**Clean-arch:** `EXTRACT_DOCTRINE_DOC` to arch-ban-rules.md.
**SOLID:** `KEEP_AS_H4_PROSE` — ban rule is specific to materialization's cache-path invariant.

This is a genuine tension. The ban rule `arch-ban-hardcoded-cfdb-cache-path.cypher` enforces materialization's cache-path invariant. It changes when THAT invariant changes. However, cfdb ban-rules as a class are enforcement artifacts that span the workspace — they are not "owned" by any concept, they are ABOUT concepts.

**SOLID final verdict for row 25: KEEP_AS_H4_PROSE.** The enforcement section in repo_materialization.md specifically names which ban rule enforces which invariant. This is per-concept enforcement documentation. A centralized arch-ban-rules.md would need to cross-reference back to the concept to explain WHY the rule exists — that creates a documentation split-brain. The fence rule lives in `.cfdb/queries/`; its WHY lives in the spec. Keep the WHY co-located with the concept.

This is a clean disagreement with clean-arch. ISP supporting SOLID: the enforcement section is used by readers of the materialization concept, not by readers of a global ban-rule catalog. No co-reuse benefit from extraction.

---

### Row 36 (Migration plan) — SOLID-lens: DO NOT DELETE YET

**Clean-arch:** `DELETE_TRANSIENT` (confirms brief 1a-3 completion check).
**Code verification result:**
- `sanitize_target_repo_slug` still exists in `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/anchor_resolver.rs:43`
- This means brief 1b (or later) has NOT fully landed — the legacy free-function is still in use.
- The migration plan documents an in-progress migration, NOT a completed one.

**SOLID verdict for row 36: KEEP_AS_H4_PROSE until migration completes.** Override the TRANSIENT_CANDIDATE tag. Do not delete until `sanitize_target_repo_slug` is removed from production code and briefs 1b–3 have landed.

---

### Row 35 (Migration appendix — beta-b collapse) — SOLID-lens: CONFIRM DELETE

**Code verification result:** `BriefState::Authoring`, `BriefState::Verifying`, `BriefState::Reviewing`, `PhaseGates`, `ReworkTarget` are all absent from `orchestrator-types/src/lifecycle.rs`. The beta-b collapse is complete. `DELETE_TRANSIENT` confirmed.

---

### Row 48 (Ubiquitous language) — SOLID-lens contested

**Clean-arch:** `EXTRACT_DOCTRINE_DOC` to ubiquitous-language.md.
**SOLID initial:** `KEEP_AS_H4_PROSE` — materialization terminology changes when materialization concept changes.

After reading the content: the section defines "materialization" vs "materialized snapshot", the canonical `commit_sha` term, `cache_root` vs `work_root`, and explicitly says "workspace is banned as a synonym". The ban on the word "workspace" in the materialization context is CROSS-CUTTING — it affects every crate that touches materialization output. This is not just per-concept documentation; it is domain language policy for the whole system.

**Revised SOLID verdict for row 48: AGREE with clean-arch EXTRACT_DOCTRINE_DOC.** The ubiquitous language section in repo_materialization.md serves cross-cutting readers. Its synonym bans and canonical term definitions need to be visible to authors in every context that references materialization. Co-locating under `docs/ubiquitous-language.md` (or `docs/context-map.md` / `docs/domain-glossary.md`) follows CCP: all ubiquitous-language entries change together when domain vocabulary is standardized.

---

### Row 44 (Substrate-auth probe) — SOLID-lens endorsement

**Clean-arch:** `PROMOTE_TO_H2` as `## AuthProbe` in `intake_validation.md`.

ISP argument: `AuthProbe` / `ProbeRunner` has its own pub trait surface (`orchestrator-runtime/src/auth_probe.rs`). Embedding it as an H4 under `## IntakeError` forces readers of `IntakeError` to depend on probe documentation they may not need (trait implementors only need to see the port, not the error type). A `## AuthProbe` H2 in `intake_validation.md` (or a dedicated `auth_probe.md`) segregates the interface: the probe port readers see only the port; the error type readers see only the error surface.

**SOLID endorsement for row 44: PROMOTE_TO_H2 is correct.** CRP supporting: auth probe and intake error serve different consumers (probe runners vs error handlers). Separating them reduces forced co-reading.

---

### SOLID summary table

| Row | Clean-arch | SOLID verdict | Agree? |
|-----|-----------|---------------|--------|
| 1–10 cluster | KEEP/MERGE (per-row) | KEEP/MERGE (per-row) — same reasoning, SRP confirms | Yes |
| 11–12 cluster | EXTRACT_DOCTRINE_DOC | AGREE (CCP: context maps change together) | Yes (revised) |
| 14 | EXTRACT_DOCTRINE_DOC | AGREE (cross-cutting alias/rejection doctrine) | Yes (revised) |
| 25 | EXTRACT_DOCTRINE_DOC | KEEP_AS_H4_PROSE — ban WHY belongs with the concept | **Contested** |
| 36 | DELETE_TRANSIENT | KEEP_AS_H4_PROSE — migration incomplete (sanitize_target_repo_slug still live) | **Override** |
| 35 | DELETE_TRANSIENT | CONFIRM DELETE — beta-b collapse verified complete | Yes |
| 48 | EXTRACT_DOCTRINE_DOC | AGREE (cross-cutting synonym bans) | Yes (revised) |
| 44 | PROMOTE_TO_H2 | AGREE (ISP: separate trait surface from error type) | Yes |

**Contested rows requiring synthesis decision:**
- Row 25: SOLID says KEEP_AS_H4_PROSE; clean-arch says EXTRACT_DOCTRINE_DOC.
- Row 36: SOLID says KEEP (migration incomplete); clean-arch says DELETE (pending verification). Code verification resolves: KEEP until migration completes.

**No contested row requires code changes.** All contested dispositions are spec-placement decisions only.

