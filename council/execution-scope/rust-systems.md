# Rust-Systems Lens — Execution Bounded-Context Scope

## §1 Archaeology

### Module layout vs. spec groupings

`orchestrator-runtime/src/lib.rs` exposes 20+ `pub mod` entries with no
organizational hierarchy. The two modules directly corresponding to the
spec's proposed split boundaries are:

- `pub mod spawner;` — `crates/orchestrator-runtime/src/spawner.rs` (1246 lines)
- `pub mod workspace;` — `crates/orchestrator-runtime/src/workspace.rs` (728 lines)

These are already distinct modules inside one crate. The module boundary
**already exists**; it is only the spec doctrine that conflates them into
one bounded context. A spec split would reflect, not create, the existing
module boundary.

Pub surfaces per module:

**spawner.rs pub items** (struct/trait/fn level):
- `AgentStartup<'a>` (line 34)
- `TeamContext` (line 46)
- `RoutedMessage` (line 51)
- `AgentHandle` (line 60)
- `AgentOutcome` (line 67)
- `RunAgentCtx<'a>` (line 77)
- `PodmanSpawner` (line 113)
- `Spawner` trait (line 101)
- `forge_host_is_agency_lab` (line 833)
- `rewrite_loopback_redis_url` (line 859)
- `agency_lab_ssl_bypass_env_args` (line 911)
- `container_redis_endpoint` (line 888)
- `check_container_sha_freshness` (line 1031)
- `augment_role_with_profile` (line 1136)
- `resolve_role_with_packs` (line 1180)

**workspace.rs pub items**:
- `BriefWorkspace` (line 70)
- `TerminationDisposition` (line 89)
- `allocate_at` (line 338)
- `allocate` (line 238)
- `ensure_bare_clone` (line 147)
- `disposition_for` (line 102)
- `scan_workspaces` (line 450)
- `gc_run` (line 532)
- `destroy` (line 553)
- `destroy_with_disposition` (line 390)
- `sweep_orphan_branches` (line 571)
- `WorkspaceEntry` (line 434)
- `GcTarget` (line 523)
- Two `#[doc(hidden)]` test hooks: `__bare_clone_locks_for_test` (line 719),
  `__lock_for_bare_for_test` (line 726)

**Verdict:** two groupings already exist structurally. A spec split would
name what the module boundary already implies.

### Does spec split require crate split?

No. The split would only affect `specs/concepts/*.md` files. Both
`spawner.rs` and `workspace.rs` remain inside `orchestrator-runtime`.
The `pub mod spawner;` and `pub mod workspace;` lines in `lib.rs` (lines
34 and 39) stay unchanged. No Cargo.toml changes. No dependency graph
changes. Spec scope and crate scope are orthogonal here.

### Pub surface impact of any split

**`container_name` visibility (the #665 drift item):**

`PodmanSpawner::container_name` is `fn container_name` (private, line 121
in spawner.rs). Three callsites reconstruct the format inline:

- `cli_abort.rs:195` — `format!("agentry-{agent_id}")`
- `daemon_resume.rs:363` — `format!("name=agentry-{agent_id}")` (different —
  includes the `name=` filter prefix, so it's a different pattern)
- `watchdog.rs:454` — `format!("agentry-{agent_id}")`

The spec's `#### Operational invariants` at `execution.md` (post-#665)
documents this drift and notes the fix is deferred: "make helper `pub`,
route the three callsites through it."

A spec split does NOT force this fix. The private helper and the three
inline reconstructions exist regardless of whether the spec says
"execution" or "spawner". However, the fence rule
`arch-ban-inline-container-name.cypher` — queued in the spec's fence
roadmap — does require the helper to be made `pub` before the ban can
land (because `cli_abort`, `daemon_resume`, and `watchdog` live in the
same crate and would need to call it).

**`workspace.rs` visibility:** all workspace pub items needed by
`daemon.rs`, `spawner.rs`, `cli_abort.rs`, and `lifecycle_driver.rs` are
already `pub`. No visibility changes required for either Option B or D.

**Cross-dependency direction** (critical for split feasibility):

- `spawner.rs` imports `workspace::BriefWorkspace` (line 13 and line 478).
  Direction: spawner → workspace.
- `workspace.rs` has zero imports from `spawner`. No cycle.
- `daemon.rs` imports both independently (`workspace::{self, BriefWorkspace}`
  at line 19, `spawner::{PodmanSpawner, ...}` at line 17).

This confirms workspace is the lower-level module; spawner depends on it.
A spec split must preserve this direction: `spawner.md` (or narrowed
`execution.md`) cites `brief_workspace.md` as a dependency; not vice
versa.

### Feature flags / cfg gates

`orchestrator-runtime/Cargo.toml` has **no `[features]` section**. There
are zero `#[cfg(feature = "...")]` gates in the crate.

The arch ban on inline `#[cfg(test)]` in `src/` is already enforced. All
six mentions of `#[cfg(test)]` in `src/` are comment prose (e.g.
`spawner.rs:830`, `workspace.rs:716`) explaining WHY the test hooks are
in the pub surface instead of behind `#[cfg(test)]`. No actual
`#[cfg(test)]` blocks exist in `src/`. This is confirmed and clean.

### Object safety check

The `Spawner` trait (spawner.rs:100-109):
```
#[async_trait]
pub trait Spawner: Send + Sync {
    async fn run_agent(&self, ctx: RunAgentCtx<'_>, conn: &mut ConnectionManager) -> Result<AgentOutcome>;
}
```

`async_trait` desugars `async fn` to `-> Pin<Box<dyn Future>>`, which IS
object-safe. No `Sized` bound, no generic type parameters on the method.
The trait is used as `Arc<dyn Spawner>` or `Box<dyn Spawner>` — confirmed
in `daemon.rs`.

A spec split changes nothing about this trait. It remains in `spawner.rs`
whether the spec calls the context "execution" or "spawner". Object safety
is unaffected.

### Compilation cost

Single crate, single compilation unit. No split here. The module
decomposition inside `orchestrator-runtime` is already done. Spec split =
zero compile cost change.

### Cargo.toml migration scope

Zero. No Cargo.toml files change under Option B or D. This is a
doctrine-only split.

## §2 Recommendation

**Option D** — split out the filesystem concepts into a new
`specs/concepts/brief_workspace.md`; keep container substrate + messaging
together in `execution.md` (or rename to `spawner.md`).

Rationale from Rust-systems evidence:

1. **Module boundary already exists.** `workspace.rs` and `spawner.rs` are
   already separate modules. The spec split formalizes what the code already
   says. There is no implementation gap to bridge.

2. **Spawner depends on workspace, not vice versa.** `spawner.rs:13` imports
   `workspace::BriefWorkspace`. The dependency is one-directional. A
   two-spec split with `brief_workspace.md` as a lower-level context that
   `spawner.md` (or `execution.md`) cites as a customer is structurally
   accurate.

3. **Messaging cannot be cleanly separated without a cycle.** `TeamContext`
   and `RoutedMessage` live in `spawner.rs` (lines 46-56) and are part of
   `AgentStartup` (line 34) and `RunAgentCtx` (line 86). They are
   struct fields, not traits. Pulling them into a third `messaging.md` spec
   requires either: (a) a third Rust module, or (b) a cross-spec reference
   where `spawner.md` cites `messaging.md` for two structs it directly
   owns. Option C's benefit doesn't justify the citation complexity when
   `TeamContext`/`RoutedMessage` have no callers outside the spawner module
   except through `daemon.rs`'s orchestration loop. Keep them in
   `execution.md` / `spawner.md`.

4. **No crate split required.** Option D achieves the spec clarity goal with
   zero Cargo.toml changes, zero pub-surface changes, zero compile cost
   impact.

5. **Option A accumulates divergent invariant clusters** under one spec
   heading. The container-substrate operational invariants (7 bullets in
   `execution.md` post-#665) have nothing to do with the workspace
   retention/GC invariants that will eventually need their own prose. One
   spec with two unrelated invariant clusters is a friction point for fence
   rule citations and future readers.

Proposed canonical names:
- Retain `specs/concepts/execution.md` narrowed to container substrate +
  messaging surface (12 concepts).
- New `specs/concepts/brief_workspace.md` for filesystem lifecycle (4
  concepts: `BriefWorkspace`, `TerminationDisposition`, `WorkspaceEntry`,
  `GcTarget`).

If the DDD lens prefers renaming the substrate spec, `spawner.md` is
accurate, but the rename adds Cargo.toml-style churn to spec file paths
without adding clarity that "execution" doesn't already carry post-
narrowing.

## §3 Contested Non-Negotiables

**Non-negotiable 1:** The spec split must not require a crate split. Both
resulting spec docs cite types in `orchestrator-runtime`; the Cargo
dependency graph does not change. Any recommendation that implies moving
`workspace.rs` or `spawner.rs` into separate crates is disproportionate
to the doc-only scope of this council (see target.md §8: "no source
changes in the resulting PR").

**Non-negotiable 2:** `container_name` must become `pub` before
`arch-ban-inline-container-name.cypher` lands, regardless of which spec
option is chosen. This is an orthogonal code fix, not a spec question —
but it is load-bearing for the fence rule's correctness. Whichever spec
owns `PodmanSpawner` must document the fence pre-requisite.

**CONTESTED — Non-negotiable 3:** Option C (three-way split extracting
`TeamContext`/`RoutedMessage` into a `messaging.md`) should be rejected on
Rust-systems grounds. Both structs are defined in `spawner.rs`, have no
independent Rust module boundary, and have no callers outside the
spawner's own module boundary except `daemon.rs` via the `TeamContext`
field in `RunAgentCtx`. A messaging spec without a messaging module is a
spec-code divergence from day one. If the DDD lens or solid-architect lens
argues strongly for Option C, the counter-condition is: a separate
`messaging.rs` module must be created first, moving `TeamContext` and
`RoutedMessage` out of `spawner.rs`. That is a code change, not doc-only
— which exceeds the council's scope per target.md §8. **I suspect the
DDD-specialist will contest this and argue for C on bounded-context purity
grounds without requiring the module move. The Rust-systems position is
that spec-code alignment is a hard prerequisite for any split.**

**CONTESTED — Non-negotiable 4:** `WorkspaceEntry` and `GcTarget` are
operator-facing CLI concepts (`agentry-workspace` binary) with zero
coupling to the container substrate. They must go into `brief_workspace.md`
under any split option. If another lens argues they should stay in
`execution.md` because they're "part of the same runtime," that conflicts
with the module evidence: they live in `workspace.rs`, not `spawner.rs`,
and the binary that consumes them (`agentry-workspace.rs`) imports from
`workspace` only. **I suspect the clean-arch lens may agree on this one.**
