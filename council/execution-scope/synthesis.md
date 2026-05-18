# Council synthesis — `execution`/`spawner` bounded-context scope

> 4-lens council convened 2026-05-18 (ddd-specialist, clean-arch,
> rust-systems, solid-architect). Total CONTESTED markers across §3
> verdicts: 8. Genuine cross-lens contention (≥3 lenses on opposing
> sides of one decision): **0**. No re-framing round required.

## §1 — Convergences (unanimous or 3-of-4)

| Question | Resolution | Lens consensus |
|---|---|---|
| Is "Execution" a single bounded context as authored today? | **No.** Three independent change-drivers (substrate, filesystem, messaging) coexist; the filesystem cluster has its own consumer (`agentry-workspace` binary uses 0/7 substrate concepts) proving CRP divergence. | 4/4 |
| Which structural option? | **Option B** — two-way split: container substrate + messaging stay together; filesystem extracts to a new spec. | 4/4 (rust-systems labelled it Option D but the mechanical content is identical to B; the dissent is on naming, not extraction) |
| Should messaging extract to a third spec (Option C)? | **No, rejected.** `TeamContext` and `RoutedMessage` are defined in `spawner.rs:46-56`, are fields of `AgentStartup`/`RunAgentCtx`, and are produced/consumed by `Spawner::run_agent` at the trait boundary. No independent module exists; a messaging-only spec would be spec-code divergence from day one. | 4/4 |
| Crate split required? | **No.** All 15 concepts live in `orchestrator-runtime`; the existing module seam (`workspace.rs` vs. `spawner.rs`, one-way import `spawner → workspace`) is already present. Spec split formalizes the existing code boundary. | 4/4 |
| `Error` and `Result` placement | Stay with `spawner.md` (the renamed residual). They're the runtime's error union — they cross both substrate and filesystem concerns but the runtime boundary owned by the substrate spec is the natural home. | 4/4 |

## §2 — Decision: Rename residual to `specs/concepts/spawner.md`

3 of 4 lenses (DDD, clean-arch, solid) explicitly recommend renaming
`execution.md` to `spawner.md`. Rationale stacked from each lens:

- **DDD (ubiquitous language):** the code names the trait `Spawner` and
  the adapter `PodmanSpawner`. The narrowed spec's responsibility is
  "running work in a container substrate"; `spawner` matches both the
  code vocabulary and the platform-engineer persona.
- **Clean-arch (Screaming Architecture):** "Execution" names a process
  verb ("when does this run?"), not a bounded context ("what does this
  do?"). With filesystem extracted, the residual spec screams "container
  substrate lifecycle" — `spawner.md` matches that scream.
- **Solid (SRP name alignment):** narrowed responsibility = "running a
  single role inside a container substrate and routing inter-role
  messages." `spawner.md` is the canonical-name-for-the-canonical-
  responsibility.
- **Rust-systems (dissenting on rename, not on extraction):** considers
  the rename "Cargo.toml-style churn without adding clarity." The
  lens does NOT oppose the rename; it considers it neutral.

**Resolved**: rename. The screaming-architecture + ubiquitous-language
+ SRP-alignment arguments stack across three lenses; rust-systems's
neutral cost objection does not outweigh.

## §3 — Concept membership post-split

### `specs/concepts/spawner.md` (renamed from `execution.md`) — 11 concepts

| Concept | Source line | Role |
|---|---|---|
| `Spawner` | execution.md:112 | Port trait (one method `run_agent`) |
| `PodmanSpawner` | execution.md:125 | Production adapter |
| `RunAgentCtx` | execution.md:118 | Borrowed input bundle |
| `AgentStartup` | execution.md:14 | Stdin JSON bundle |
| `AgentHandle` | execution.md:89 | Teardown-facing reference |
| `ContainerHandle` | execution.md:95 | Dashboard-facing reference |
| `AgentOutcome` | execution.md:107 | Post-run record |
| `TeamContext` | execution.md:64 | Per-role inbound message container |
| `RoutedMessage` | execution.md:69 | Inter-role message envelope (DAG-execution prose relocates to `registry.md` — see §5) |
| `Error` | execution.md:140 | Runtime error type |
| `Result` | execution.md:146 | Runtime Result alias |

H1 prose (synthesized from DDD + solid recommendations):

> *"The bounded context that owns running a single role inside a
> container substrate — spawn, stdin bundle, event stream, permit
> enforcement, inter-role message delivery, and outcome collection.
> Consumes `BriefWorkspace` from the filesystem context as a bind-
> mount source; produces verdicts consumed by `outcome`."*

Operational invariants section (the 7 substrate contracts from #665)
moves intact. Fence-rule roadmap stays.

### `specs/concepts/brief_workspace.md` (new) — 4 concepts

| Concept | Source line | Role |
|---|---|---|
| `BriefWorkspace` | execution.md:20 | Per-brief host scratch directory |
| `TerminationDisposition` | execution.md:29 | TearDown / Preserve verdict-driven decision |
| `WorkspaceEntry` | execution.md:39 | Operator-facing triage record (`agentry-workspace` CLI) |
| `GcTarget` | execution.md:46 | Single-pass GC result |

H1 prose (synthesized from DDD + solid):

> *"The bounded context that owns the per-brief host filesystem
> lifecycle — allocation, bind-mount declaration, retention policy,
> teardown disposition, and operator GC. Consumed by `spawner` (as a
> bind-mount source for the container substrate) and by the
> operator-facing `agentry-workspace` CLI binary."*

Operational invariants section: **deliberately omitted in the initial
split PR**. Filesystem invariants (worktree allocation contract,
retention TTL, GC predicates, teardown disposition rules,
orphan-branch sweep) require a separate archaeology pass — none of the
lenses had file:line cites for them. A follow-up PR or council should
codify these.

## §4 — Cross-references

Bidirectional prose-only citations (no graph-specs edges since edge
bullets are not used in agentry specs):

- `spawner.md` H1 prose names `brief_workspace.md` as the source of
  `BriefWorkspace` (the optional `RunAgentCtx.workspace` field's type).
- `brief_workspace.md` H1 prose names `spawner.md` as the consumer
  (bind-mount source) and `outcome.md` indirectly via the verdict
  that drives `TerminationDisposition`.
- No circular dependency — citations are prose, not type-level.

## §5 — Prose relocation to `registry.md`

DDD lens noted (§2 R4) that the DAG-execution semantics currently
described in `execution.md:78-87` (under the `RoutedMessage` H2
section) describe **routing rules**, not message shape:

> "Roles with no inbound edges fire first; roles with multiple
> inbound edges fire when ALL their upstreams have shipped (the
> join). Sibling roles with identical upstream sets run concurrently
> via `tokio::join!`."

This is a property of `team.message_graph` (owned by `registry.md`),
not a property of `RoutedMessage` (the envelope type). The prose
should migrate to `registry.md`'s `message_graph` prose. This is
prose relocation, not type migration; `RoutedMessage` stays in
`spawner.md`.

Rust-systems may consider this "no value without a type change" — but
the relocation reduces the spawner spec's surface and aligns prose
ownership with concept ownership.

**Resolved**: relocate the DAG-execution prose to `registry.md` as
part of the split PR.

## §6 — Contested resolutions

### Resolved CONTESTED items (8 total flags across 4 lenses)

| Item | Origin lens | Resolution |
|---|---|---|
| TeamContext/RoutedMessage staying with spawner | DDD R1 (vs. clean-arch) | RESOLVED — clean-arch independently agreed |
| DAG prose relocation to registry.md | DDD R2 (vs. rust-systems) | RESOLVED — synthesis adopts, rust-systems's concern noted but not blocking |
| brief_workspace.md as peer context vs. child layer | DDD R3 (vs. clean-arch) | RESOLVED — clean-arch §2 explicitly endorses peer-context shape |
| `ConnectionManager` port-purity violation | clean-arch R1 (vs. rust-systems) | **DEFERRED** — see §7 |
| `WorkspaceAllocator` port abstraction needed | clean-arch R2 (vs. solid) | RESOLVED in NEGATIVE — solid R3 + DDD agree no new port needed for doc-only split |
| "Execution" fails Screaming Architecture | clean-arch R3 | RESOLVED in POSITIVE — rename to `spawner.md` |
| Option A indefensible post-#665 | clean-arch R4 (vs. DDD) | RESOLVED — DDD §2 explicitly rejects A |
| Option C trait split for messaging | solid R3 (vs. rust-systems) | RESOLVED — rust-systems §3 N3 independently rejects C |
| Filesystem split mandatory | solid R1 | RESOLVED — 4/4 agree |
| Spawner trait stays single-method | solid R3 (vs. rust-systems) | RESOLVED — rust-systems didn't argue for trait split |

### Cross-lens contention count: 0

No item has ≥3 lenses on opposing sides. The DEFERRED `ConnectionManager`
finding is contested between 2 lenses on different axes (clean-arch's
principle vs. rust-systems's practical-necessity stance), but rust-
systems did not explicitly contest the finding — only the timing of
fixing it.

## §7 — Out of scope (follow-up work surfaced)

These are findings the council surfaced but does not action in the
split PR. Each becomes a follow-up issue or PR:

1. **`Spawner::run_agent` port-purity violation** (clean-arch §1 + §3
   R1). `Spawner::run_agent` takes `&mut ConnectionManager` —
   infrastructure type in port signature. The clean-arch lens insists
   this is a real port violation; the synthesis defers the fix to a
   separate PR (and possibly a separate council) because:
   - The fix likely requires introducing a `TraceWriter` (or
     equivalent) port abstraction.
   - The cost/benefit trade-off (clean-arch vs. rust-systems) was
     explicitly flagged CONTESTED.
   - The fix is code-side, not doc-side, exceeding this council's
     doc-only scope (target.md §8).

   **Action:** file an issue. The new `spawner.md` operational
   invariants section can note the open port-purity question in a
   subsection like "#### Known port-purity open question (not enforced
   by graph-specs)".

2. **Filesystem operational invariants** for `brief_workspace.md`.
   The split PR creates the spec shell with type bindings. A follow-up
   archaeology + council pass codifies the prose contracts:
   - Worktree allocation contract (bare clone + branch shape)
   - Retention TTL semantics (Shipped → teardown, others → preserve)
   - GC predicates (`gc_run` pass logic, dry-run semantics)
   - Teardown disposition rules (`disposition_for(verdict_str)` map)
   - Orphan-branch sweep invariant (does it exist? not yet
     confirmed in any spec)

3. **`PodmanSpawner::container_name` pub-ification** (rust-systems
   §3 N2 + #665 fence roadmap). Already queued in `spawner.md`'s
   Fence-rule roadmap section; the split preserves the queue.

4. **`Spawner` trait complexity** (solid §3 R3). The
   `run_agent` body has cognitive complexity 82 per ra-query. Not
   blocking the split; solid argues complexity is implementation, not
   trait shape. A follow-up could decompose `run_agent` internally
   without changing the trait surface.

## §8 — Split PR scope

This council's deliverable is **the synthesis** (this document) plus
the lens verdicts. The actual spec split — creating
`specs/concepts/brief_workspace.md`, renaming `execution.md` →
`spawner.md`, relocating the DAG prose to `registry.md` — is a
**follow-up PR** that uses this synthesis as its prescription.

That follow-up PR will:

- Rename: `git mv specs/concepts/execution.md specs/concepts/spawner.md`
- Edit the renamed file: narrow scope (remove the 4 filesystem H2
  sections; refine H1 prose per §3 above; relocate DAG prose to
  registry.md).
- Create: `specs/concepts/brief_workspace.md` with the 4 filesystem
  H2 sections (prose copied from execution.md's current H2 bodies)
  and the new H1 prose per §3 above.
- Edit `specs/concepts/registry.md` to absorb the DAG-execution
  prose under its `message_graph` section.
- Verify `graph-specs check` and `scripts/arch-check.sh` exit 0 after
  the move.

No code changes. Doc-only. Same-PR scope per agentry methodology
("one rule per PR" generalized to "one structural change per PR").

## §9 — What this council did NOT decide

- The H1 wording for either spec was synthesized from the lens
  recommendations but is not normative; the split PR can refine.
- The exact subsection structure inside the new `brief_workspace.md`
  (whether to subdivide invariants by lifecycle phase, etc.).
- Whether `Error` and `Result` should eventually move to a separate
  `errors.md` housekeeping spec — solid considered it; synthesis
  keeps them in `spawner.md` for now per 4/4 convergence; can be
  revisited if the crate's error surface grows.

---

_4-lens council, doc-only deliverable. Spec split PR follows._
