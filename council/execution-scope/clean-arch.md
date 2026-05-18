# Clean Architecture Lens — `execution.md` scope review

## §1 archaeology

### Is `Spawner` a true port? Is `PodmanSpawner` a true adapter?

**Verdict: `Spawner` is structurally a port, but its signature admits an infrastructure type that taints it.**

`Spawner` is defined at `crates/orchestrator-runtime/src/spawner.rs:101-109`:

```rust
#[async_trait]
pub trait Spawner: Send + Sync {
    async fn run_agent(
        &self,
        ctx: RunAgentCtx<'_>,
        conn: &mut ConnectionManager,
    ) -> Result<AgentOutcome>;
}
```

The second parameter `conn: &mut ConnectionManager` is `redis::aio::ConnectionManager` — a concrete Redis infrastructure type. This is a **port-purity violation** under clean architecture. A port trait may not name infrastructure types in its method signatures; only domain types, stdlib types, and async-trait mechanics are permitted. The `ConnectionManager` belongs in the adapter, not in the port boundary.

The intent of `Spawner` is correct — it abstracts the "run an agent on some substrate" operation so PodmanSpawner, a hypothetical DockerSpawner, or an InMemorySpawner for tests can all implement it. But the leaking `ConnectionManager` parameter means the port is actually "spawn an agent AND have a Redis connection ready", coupling every implementor to Redis. If the system later wanted a substrate that logs to a different store, it would still be forced to accept a Redis handle.

**`PodmanSpawner` is a true adapter** — it wraps `tokio::process::Command::new("podman")` and translates the substrate-agnostic `RunAgentCtx` into Podman-specific invocations. It clearly belongs in the outer (infrastructure) layer, which is correct.

### What hexagonal layer does `BriefWorkspace` belong to?

`BriefWorkspace` is not a port and not an entity in the DDD sense. Clean architecture would place it as a **filesystem infrastructure type** — it wraps a `PathBuf` and all its operations (`allocate`, `destroy`, `ensure_bare_clone`, etc.) invoke `tokio::process::Command::new("git")` and `tokio::fs::*`. This is solidly in the outer infrastructure layer.

The spec places `BriefWorkspace` alongside `Spawner` in the same bounded context, but their layering differs sharply:

- `Spawner` = port abstraction (outer-facing trait in the ports layer, naming the boundary between application and infrastructure)
- `BriefWorkspace` = infrastructure entity (no port interface exists for workspace operations — the daemon calls `workspace::allocate`, `workspace::destroy_with_disposition` directly without any trait indirection)

The `workspace.rs` module (`crates/orchestrator-runtime/src/workspace.rs:17`) only imports `crate::{Error, Result}` — it has no upward dependency on `spawner.rs`. The `spawner.rs` imports `workspace::BriefWorkspace` at line 13 and holds a reference to it in `RunAgentCtx.workspace` at line 86. This means the dependency is: **spawner → workspace**, not the reverse. There is no circular dependency between the two modules.

### Does the daemon's composition root wire the spec's contents as a single layer or multiple?

`daemon.rs::run` (lines 172-551) instantiates `PodmanSpawner::new()` at line 172 and wires it as the concrete implementation. The daemon also directly calls:
- `workspace::sweep_orphan_branches` (line 90)
- `workspace::allocate` (line 1106, in `handle_brief`)
- `workspace::destroy_with_disposition` (line 1664)
- `workspace::disposition_for` (line 1663)

The daemon passes the `BriefWorkspace` through to the spawner via `RunAgentCtx.workspace` (a borrowed reference). The composition root is wiring **two distinct infrastructure subsystems** — the container substrate (PodmanSpawner) and the filesystem substrate (workspace module) — treating them as peers within the same task function. The daemon function `handle_brief` is doing double duty as an orchestration site for both concerns.

**There is no adapter selection happening at a single composition root that could be swapped.** The workspace operations are called directly — there is no `WorkspaceAllocator` port that could accept an `InMemoryWorkspace` test double or an `S3Workspace` alternative.

### Dependency direction: would any proposed split introduce a cycle?

Current dependency graph (clean-arch analysis of the module level):

```
daemon.rs → spawner.rs (uses Spawner trait, PodmanSpawner, TeamContext, RoutedMessage)
daemon.rs → workspace.rs (uses BriefWorkspace, allocate, destroy, disposition_for)
spawner.rs → workspace.rs (uses BriefWorkspace in RunAgentCtx)
workspace.rs → (no dependency on spawner or daemon)
```

This is a clean DAG: `workspace ← spawner ← daemon`, with `daemon` also pointing directly at `workspace`.

**Option B (two-way spec split: spawner + workspace) introduces zero cycles** in the module graph — the dependency arrows already run in one direction. Splitting the spec mirrors the existing module seam.

**Option C (three-way: spawner + workspace + messaging) requires analysis.** `TeamContext` and `RoutedMessage` are defined in `spawner.rs` (lines 46-56) and consumed in `daemon.rs` for message routing. If a messaging spec split implied extracting `TeamContext`/`RoutedMessage` into a separate module, `spawner.rs` would depend on that module (it produces `RoutedMessage` in the outbox), and `daemon.rs` would also depend on it. No cycle would result since `workspace.rs` does not reference messaging types. Option C is cycle-safe at the module level, but would require moving types that currently live in `spawner.rs`.

### Where does `execution.md`'s H1 prose align with expected port boundaries?

The H1 reads: "Execution is the customer of `briefing` + `registry` + `permits`; it is the supplier of `outcome`."

Clean architecture's view: if "Execution" is the application layer orchestrating use cases, its **inbound ports** are what drives it (briefs arriving via Redis) and its **outbound ports** are `Spawner` (for substrate) and `outcome` (verdict writing). Under this reading, `BriefWorkspace` belongs to a **secondary adapter** — it is an output-side infrastructure concern (write files, run git) that the application layer uses via direct calls, NOT through a port. This is a missing port abstraction: the application layer (daemon) reaches through the infrastructure boundary to call `workspace::allocate` directly instead of through a `WorkspaceAllocator` port.

This is the most significant clean-arch finding: **the filesystem concern has no port**. The container substrate has one (`Spawner`). The filesystem does not. This asymmetry is invisible at the spec level today because both concerns live in the same `execution.md`.

### Port purity audit summary

| Item | Infrastructure type in signature? | Verdict |
|---|---|---|
| `Spawner::run_agent` | Yes — `redis::aio::ConnectionManager` (line 107) | Port IMPURE |
| `BriefWorkspace` | N/A — not a port trait | Not a port |
| `RunAgentCtx` | No infrastructure types — `VerifyingKey` is crypto, not infra; `Profile` is a value type | Acceptable |
| `AgentOutcome` | No infrastructure types | Pure |
| `TeamContext` / `RoutedMessage` | `chrono::DateTime<chrono::Utc>` (line 56) | Acceptable (value-level type) |

**`ConnectionManager` in the `Spawner` trait signature is a first-class port-purity violation.** It leaks the Redis infrastructure type into what should be a substrate-abstraction boundary.

---

## §2 recommendation

**Option B — two-way spec split: `spawner.md` + `brief_workspace.md`.**

Rationale grounded in clean architecture:

1. **Two distinct port/infrastructure shapes coexist in one spec.** `Spawner` is a port (however impure today). `BriefWorkspace` is an infrastructure entity with no port abstraction. Bundling them in one bounded-context spec obscures this architectural difference and will continue to accumulate invariants from two independent change drivers under one heading.

2. **The module seam already exists.** `workspace.rs` has zero imports from `spawner.rs`. `spawner.rs` imports `workspace::BriefWorkspace` as a borrowed input type. Splitting the spec follows, not leads, an existing clean code boundary. No source changes required.

3. **Composition root clarity.** When `execution.md` is one spec, a future reader cannot tell which half of the spec's content represents the port boundary (where substrate selection happens) vs. the infrastructure concern (where filesystem ops happen). Splitting makes this visible: `spawner.md` = "the boundary through which substrate plugs in"; `brief_workspace.md` = "the filesystem infrastructure that hosts per-brief state across role boundaries".

4. **`ConnectionManager` port-purity violation is now discoverable.** When `spawner.md` exists as a standalone port-spec, the fence tooling can verify: "does the `Spawner` trait method signature reference any type not in the allowed set?" Today the violation hides inside a sprawling spec that mixes infrastructure concerns.

5. **Option C (messaging split) is premature.** `TeamContext` and `RoutedMessage` are structurally coupled to the spawner: `RoutedMessage` is built inside `spawner.rs`'s read loop (lines 585-590), and `TeamContext` is a field of `AgentStartup` (lines 34-41). Extracting them would require moving type definitions while leaving the production logic in `spawner.rs`, creating a spec split that doesn't match any module boundary. The DDD seam between messaging and substrate is genuine but the code has not yet internalized it. Spec C before code C is doctrine debt.

**Proposed canonical names:**
- Retain `specs/concepts/execution.md` narrowed to spawner/substrate concepts: `Spawner`, `PodmanSpawner`, `RunAgentCtx`, `AgentStartup`, `AgentHandle`, `ContainerHandle`, `AgentOutcome`, `TeamContext`, `RoutedMessage`, `Error`, `Result`. Rename to `spawner.md` if the synthesis lens agrees the name screams the right responsibility ("container substrate lifecycle").
- New `specs/concepts/brief_workspace.md`: `BriefWorkspace`, `TerminationDisposition`, `WorkspaceEntry`, `GcTarget`. H1 prose: "the per-brief host filesystem context — allocated on first workspace-declaring role, bind-mounted into containers, and torn down or preserved on team terminal verdict." Operational invariants: retention TTL, GC predicates, teardown disposition rules, worktree allocation contract, orphan-branch sweep invariant.

---

## §3 contested non-negotiables

**Rule 1: `Spawner::run_agent`'s `ConnectionManager` parameter is a port-purity violation and must be fixed before the `Spawner` port is cited as "clean" in any future spec.**

The connection should be managed inside the adapter, not threaded through the port. The current shape forces every `Spawner` implementor to accept and use a Redis connection, binding a substrate-abstraction boundary to a specific message broker. An `InMemorySpawner` test double still must accept a `ConnectionManager` it ignores.

**CONTESTED** — rust-systems may argue that `ConnectionManager` threading is a practical necessity given how tokio tasks share the async runtime and that extracting it would require an `Arc<dyn TraceWriter>` abstraction whose cost exceeds the benefit. The clean-arch lens insists the principle stands regardless of convenience.

**Rule 2: `BriefWorkspace` is infrastructure, not a domain entity, and must not be described in the same spec section as `Spawner`.**

`BriefWorkspace` has no port abstraction. It is called directly by the daemon application layer. This is the "missing port" finding. A clean-arch reading says: if the workspace is infrastructure, either (a) define a `WorkspaceAllocator` port and put it in the ports spec, or (b) accept that workspace is purely infrastructure and put its spec in `brief_workspace.md` separately from the spawner port. The current grouping under `execution.md` implies they are the same kind of thing; they are not.

**CONTESTED** — solid-architect may push back that adding a `WorkspaceAllocator` port is over-engineering when there is exactly one implementation and no test-double need. The clean-arch lens acknowledges this but notes the spec split is independent of whether a port abstraction is ever added — the spec can describe infrastructure directly as long as it doesn't conflate two different infrastructure concerns under one bounded-context label.

**Rule 3: `execution.md`'s H1 name "Execution" fails the Screaming Architecture test.**

"Execution" names a process verb, not a bounded context. It answers "when does this run?" not "what does this do?". Two distinct answers coexist: "this manages container substrate lifecycle" and "this manages per-brief filesystem scratch space". These scream different things. Keeping them under one name suppresses both screams.

**NOT CONTESTED** — all lenses are expected to agree that two independent change drivers (container substrate evolution vs. filesystem lifecycle evolution) should not share a spec name.

**Rule 4: Option A (status quo) is indefensible from a clean-arch standpoint once the `#665` operational invariants landed.**

The invariants section now has seven substrate-specific contracts (all citing `spawner.rs` line numbers: 122, 311, 314-319, etc.). When the filesystem invariants land, they will cite `workspace.rs` line numbers. A single `#### Operational invariants` section mixing two unrelated invariant clusters under one H2 is a spec that cannot be audited: a future reader cannot tell which invariants apply to which concern without reading the source files the invariants cite. Clean architecture requires that spec sections be independently auditable.

**CONTESTED** — ddd-specialist may argue that the "Execution" bounded context is legitimate as a single context and that DDD allows internal subdomains. The clean-arch lens agrees on the DDD point but rejects the doc-structure argument: "internal subdomains" does not mean "mixed invariant clusters in one prose section with no structural separator".
