# SOLID/Component-Principles Lens — `execution` bounded-context scope review

## §1 Archaeology

### SRP for "Execution"

The spec's H1 prose gives one reason to change: "running work." But examining the
15 concepts reveals **four independent change drivers**, each with its own domain
dependency signature and external event that would trigger a change:

| Change driver | Concepts affected | What triggers a change |
|---|---|---|
| Container substrate | `Spawner`, `PodmanSpawner`, `RunAgentCtx`, `AgentHandle`, `ContainerHandle`, `AgentOutcome`, `AgentStartup` | New substrate (Docker, LXC, SSH, VM), Podman API changes, permit-enforcement policy changes |
| Messaging surface | `TeamContext`, `RoutedMessage` | Message routing semantics change, DAG join rules change, `registry.md`'s `message_graph` evolves |
| Filesystem lifecycle | `BriefWorkspace`, `TerminationDisposition`, `WorkspaceEntry`, `GcTarget` | Workspace layout changes, retention policy changes, GC predicate changes, bare-clone strategy changes |
| Crate housekeeping | `Error`, `Result` | New failure modes anywhere in the crate require a new `Error` variant |

SRP is violated. "Running work" bundles four distinct axes of change into one
bounded context. The spec's operational invariants section (`execution.md:159-247`)
already shows the strain: seven invariants, all 100% substrate-scoped (container
naming, labels, kill semantics, network membership), with **zero** filesystem
invariants. This is not a neutral omission — it's structural evidence that the
filesystem concern is a different coherence unit: it has its own ambient invariants
(worktree allocation, retention TTL, GC predicates, teardown disposition) that
nobody has yet formalized because there is no spec section whose boundary would hold
them.

### CRP — Common Reuse Principle

CRP asks: when a consumer imports this component, what fraction of its traits and
types does it actually use? If consumers routinely cherry-pick a small subset,
the component forces them to depend on things they don't need — a CRP violation.

**Consumer: `bin/agentry-workspace.rs`** (lines 14-16)

```
use orchestrator_runtime::workspace::{self, BriefWorkspace};
```

Uses: `BriefWorkspace::root()`, `scan_workspaces`, `gc_run`, `WorkspaceEntry`,
`GcTarget`. Imports ZERO spawner concepts. Zero messaging concepts. Zero
`AgentHandle`, `ContainerHandle`, `TeamContext`, `RoutedMessage`, `PodmanSpawner`,
`Spawner`, `RunAgentCtx`, `AgentStartup`.

Filesystem-concept utilization: **5/13 workspace-module pub items** = 38%.
Total execution-spec utilization: **5/15 concepts** = 33%.

This consumer uses 0 of the 7 container-substrate concepts. By CRP, the component
forces it to compile against every container-substrate type anyway — because
`orchestrator-runtime` is a single crate with no feature gating between substrate
and filesystem.

**Consumer: test `captain_accept_resumes_role_chain_test.rs`** (line 42)

```
use orchestrator_runtime::spawner::{AgentHandle, AgentOutcome, RunAgentCtx, Spawner};
```

Uses 4 of the 7 container-substrate concepts. Uses 0 filesystem concepts.
Substrate-concept utilization: **4/7** = 57%. Total execution-spec: **4/15** = 27%.

**Consumer: test `messages_by_role.rs`** (line 12)

```
use orchestrator_runtime::spawner::RoutedMessage;
```

Uses 1 of 15 execution concepts = **7%**. This is an ISP violation at its sharpest:
the consumer needs the messaging surface type and has to pull the entire spawner
module to get it.

**Consumer: `daemon.rs`** (lines 17-19)

```
use crate::spawner::{PodmanSpawner, RoutedMessage, RunAgentCtx, Spawner, TeamContext};
use crate::workspace::{self, BriefWorkspace};
```

This is the only consumer that touches concepts from BOTH modules — and even here,
`workspace` and `spawner` are two separate `use` lines. The daemon is the
composition root; it SHOULD cross both concerns. Every other consumer is
single-concern.

**CRP verdict:** The 15 concepts are NOT reused together. Consumers clearly segment
into three disjoint clusters:
- Filesystem-only: `agentry-workspace` binary, workspace integration tests
- Substrate-only: spawner tests, `captain_accept_resumes_role_chain_test`
- Messaging-only: `messages_by_role` test

Co-reuse ratio for any proposed filesystem-only sub-crate (4 concepts) against
substrate-only consumers: **0%**. This is a clean CRP violation — substrate
consumers are forced to depend on the filesystem module even though they will never
call a workspace function.

### CCP — Common Closure Principle

CCP asks: do the 15 concepts change together when a requirement changes?

**Test: "Switch from Podman to Docker."**
- Changes: `PodmanSpawner` (entire impl), `spawner.rs` bootstrap assembly,
  container-name helper, label injection, network arg.
- Does NOT change: `BriefWorkspace`, `TerminationDisposition`, `WorkspaceEntry`,
  `GcTarget`, `TeamContext`, `RoutedMessage`.
- CCP ruling: **filesystem concepts and messaging concepts do NOT close with
  container-substrate changes.** They are independent.

**Test: "Change the retention policy: only preserve on `Failed`, tear down on
`ReworkNeeded` too."**
- Changes: `disposition_for` (`workspace.rs:102`), `TerminationDisposition` enum
  (possibly), and any GC documentation.
- Does NOT change: `PodmanSpawner`, `Spawner`, container labels, `TeamContext`,
  `RoutedMessage`, `AgentHandle`, `ContainerHandle`.
- CCP ruling: **substrate concepts do NOT close with filesystem policy changes.**

**Test: "Add a payload field to `RoutedMessage`."**
- Changes: `RoutedMessage` struct (`spawner.rs:51`), serialization, daemon's
  `messages_by_role_from_trace`, `TeamContext` consumers.
- Does NOT change: `BriefWorkspace`, `TerminationDisposition`, `PodmanSpawner`
  internals, container labels.
- CCP ruling: **messaging concepts close together but not with substrate or
  filesystem.**

CCP confirms three independent closure clusters matching the three change drivers.
The messaging cluster (`TeamContext`, `RoutedMessage`) is the tightest — it closes
with the `registry.md` DAG evolution, not with container-substrate changes.

### SDP / SAP — Stability and Abstractness

The current `orchestrator-runtime` crate as a whole:

- **Ce (efferent):** `orchestrator-types`, `orchestrator-infra`, Redis, Podman
  (subprocess), git (subprocess), ed25519-dalek, chrono, serde, url, tokio.
  At least 10 external dependencies.
- **Ca (afferent):** 0 other workspace crates import `orchestrator-runtime`
  (confirmed: grep across workspace Cargo.toml files returned no matches).
  The crate is a leaf — all consumers are binaries or tests within the crate itself.
- **Instability I = Ce / (Ca + Ce) = 10 / (0 + 10) = 1.0** — maximally unstable.
  This is expected for a leaf binary-producing crate.

For SAP (Stable Abstractions Principle), a component with I = 1.0 should have A = 0
(concrete, not abstract). Checking abstraction level:
- `workspace.rs`: 0 traits, all concrete types and free functions. A = 0.
- `spawner.rs`: 1 trait (`Spawner` at line 101), 7 concrete types, multiple free
  functions. A ≈ 1/17 = 0.06.

Both are concretely dominated. **D = |A + I - 1| = |0 + 1.0 - 1| = 0** for
workspace; **D ≈ |0.06 + 1.0 - 1| = 0.06** for spawner. Both sit on or very near
the main sequence. This means SAP does not penalize keeping them at their current
abstraction level.

**However**, `Spawner` as a trait is the primary seam that would allow future
substrate adapters (Docker, LXC, SSH). Its position on the main sequence is
correct. The concern is that the trait is co-located with `PodmanSpawner` (the
concrete adapter) and also with `TeamContext`/`RoutedMessage` (messaging types) and
with helper functions (`augment_role_with_profile`, `resolve_role_with_packs`) that
are profile/pack concerns, not substrate concerns. This co-location inflates the
cognitive scope of `spawner.rs` without violating the main sequence — it is a CRP
violation, not a SAP violation.

**If split (Option B or D):**

A hypothetical `brief_workspace` sub-spec would have:
- I = 1.0 (still leaf, no afferent callers outside the crate)
- A = 0 (no traits — `TerminationDisposition` is an enum, not a trait)
- D = 0 (on the main sequence)

A hypothetical `spawner` sub-spec would have:
- I = 1.0 (still leaf)
- A = 1/14 ≈ 0.07 (one `Spawner` trait among concrete types)
- D ≈ 0.07 (still main sequence)

Neither split degrades stability. Neither approaches the Zone of Pain (D > 0.3).
The split is SAP-neutral.

### ISP for the `Spawner` Trait

`Spawner` at `spawner.rs:101-109` has **one method**: `run_agent`. This is
technically narrow. But the method signature takes `RunAgentCtx<'_>`, which
bundles 8 fields (`spawner.rs:78-98`):

```rust
pub struct RunAgentCtx<'a> {
    pub brief: &'a Brief,
    pub role: &'a AgentRole,
    pub permit: &'a WorkPermit,
    pub verifying_key: &'a VerifyingKey,
    pub team_context: &'a TeamContext,        // ← messaging concern
    pub workspace: Option<&'a BriefWorkspace>, // ← filesystem concern
    pub profile: Option<&'a Profile>,
    pub default_forge_host: Option<&'a str>,
}
```

`RunAgentCtx` is a struct-argument optimisation to keep the trait to two parameters
(`ctx + conn`). The spec rationale (`execution.md:121-129`) explicitly justifies
this as a narrow signature regardless of input count. But the struct itself bundles
three concerns:
- **Substrate inputs:** `brief`, `role`, `permit`, `verifying_key`, `profile`,
  `default_forge_host`
- **Messaging input:** `team_context` (delivers upstream messages to the role)
- **Filesystem input:** `workspace` (the bind-mount target)

For ISP purposes, a test double that implements `Spawner` to verify business rules
must construct a `RunAgentCtx` with ALL eight fields, including `workspace` and
`team_context`, even if the test only cares about how the substrate handles permit
violation. This is a weak ISP violation — not enough to justify a trait split (one
method is already narrow), but it does argue that `TeamContext` and `BriefWorkspace`
belong to separate bounded contexts whose types get *threaded through* the spawner's
input struct rather than being *owned by* the spawner's spec.

The ISP analysis strengthens Option B (D): separate the filesystem spec from the
spawner spec so that `RunAgentCtx.workspace` has a clearly documented cross-context
dependency, and `TeamContext` / `RoutedMessage` can be cited as belonging to a
messaging context that the spawner consumes. ISP does NOT argue for splitting the
`Spawner` trait itself — one method is already ISP-compliant.

`run_agent` has cognitive complexity 82 (`spawner.rs:128-683`). This is not an ISP
issue — it is a SRP issue inside the *implementation*: the method drives permit
enforcement, workspace bind-mount, bootstrap command assembly, stdout event loop,
timeout, verdict computation, and trace emission. Each of these is a separate
responsibility. But this is implementation complexity, not trait interface complexity
— it is orthogonal to the spec split question.

---

## §2 Recommendation

**Option B — Two-way split: `spawner.md` + `brief_workspace.md`**

Rationale:

1. **SRP violation is real and measurable.** Three independent change drivers
   (substrate, filesystem, messaging) are confirmed by CCP analysis. Option A
   leaves the spec accumulating two unrelated invariant clusters under one heading
   — exactly the structural ambiguity the target.md flags. This is not speculative;
   it has already happened with the seven substrate invariants that have no
   filesystem parallel.

2. **CRP violation is concrete.** `agentry-workspace` binary uses 0 of 7 substrate
   concepts. Spawner-only test consumers use 0 of 4 filesystem concepts. These are
   real consumers today, not hypothetical future consumers. The split reflects the
   actual usage graph.

3. **Why not Option C?** `TeamContext` and `RoutedMessage` are tightly coupled to
   `RunAgentCtx` at the Spawner's trait boundary — the spawner reads `TeamContext`
   from its input and produces `RoutedMessage` in its outbox. Separating them into
   a third spec (`messaging.md`) would require the spawner spec to cite a messaging
   spec as a dependency, and the messaging spec would have exactly one consumer in
   this module (the spawner). This creates a spec-level dependency for a concept
   that has no independent deployable surface. The target.md correctly notes this
   creates "a downstream dependency cycle in spec citations." Additionally,
   `registry.md` already owns `team.message_graph`; the runtime's `TeamContext`
   and `RoutedMessage` are the concrete transport types for that DAG, not an
   independent bounded context. They belong with the spawner, not in a separate
   spec.

4. **Why not stay at Option A?** The operational invariants section will acquire
   two divergent clusters. Fence-rule citations will be ambiguous. `agentry-workspace`
   is already a clean filesystem-only consumer — it is living proof that the seam
   exists today in the code.

5. **SAP and SDP are neutral** — neither split degrades stability metrics. Both
   resulting specs remain on the main sequence.

**Proposed canonical names:**
- `specs/concepts/spawner.md` — owns: `Spawner`, `PodmanSpawner`, `RunAgentCtx`,
  `AgentStartup`, `AgentHandle`, `ContainerHandle`, `AgentOutcome`, `TeamContext`,
  `RoutedMessage`, `Error`, `Result`. H1: "The bounded context that owns running a
  single role inside a container substrate and routing inter-role messages."
- `specs/concepts/brief_workspace.md` — owns: `BriefWorkspace`,
  `TerminationDisposition`, `WorkspaceEntry`, `GcTarget`. H1: "The bounded context
  that owns per-brief host filesystem lifecycle: allocation, bind-mount contract,
  teardown disposition, and operator GC."

Cross-reference (prose-only, no circular import): `spawner.md` cites
`brief_workspace.md` at the `RunAgentCtx.workspace` field; `brief_workspace.md`
cites `spawner.md` at the `TerminationDisposition` consumer note (disposition
derives from `AgentOutcome.verdict`).

---

## §3 Contested Non-Negotiables

1. **The filesystem split is mandatory, not optional.** `agentry-workspace` is
   already a production binary that touches zero substrate concepts. Any status-quo
   (Option A) verdict must explain why this clean consumer is not evidence of a
   CRP violation. I do not believe such an explanation exists.

2. **`TeamContext` and `RoutedMessage` must remain in `spawner.md`, not split
   to a third spec.** They are inputs/outputs of `Spawner::run_agent` — they have
   no independent lifecycle outside the spawner's trait boundary. A third spec for
   messaging (`messaging.md`) would own types that are inseparable from the
   container execution context. **CONTESTED** — the DDD lens may argue that
   messaging is a distinct ubiquitous-language concept that `registry.md` already
   partially owns, warranting Option C. I maintain that code-level coupling
   (`RunAgentCtx.team_context`, outbox accumulation in `run_agent`) overrides
   language-level separation here.

3. **ISP does not require splitting the `Spawner` trait.** One method is already
   ISP-compliant. Any Option C argument that tries to use ISP to split the trait
   (e.g., `SpawnSubstrate` vs `MessageRouter`) would require duplicating the
   `RunAgentCtx` bundle or introducing a second trait that no current adapter
   implements separately. **CONTESTED** — the Rust-systems lens may disagree if
   it sees `run_agent`'s cognitive complexity of 82 as sufficient grounds to
   prescribe a trait split. I hold that complexity is an implementation concern,
   not a trait-interface concern.

4. **No crate split is required.** Spec scope and crate scope are orthogonal.
   `workspace.rs` and `spawner.rs` are already separate modules inside
   `orchestrator-runtime`. The spec split formalizes the seam that the module
   layout already expresses — no binary reorganization is needed.

5. **The `Error` and `Result` types stay in `spawner.md`, not in a fourth
   housekeeping spec.** They are the runtime's error union — they cross both
   substrate and filesystem concerns. Splitting them would require either
   duplication (`SpawnerError`, `WorkspaceError`) or a shared third spec for
   errors. The current union is pragmatic and the crate boundary enforces it
   already via `orchestrator-infra::Error` re-export.
