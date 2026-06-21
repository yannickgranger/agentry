# Permits

The bounded context that owns *authorization*. A `WorkPermit` is a signed,
time-bounded, scope-bounded credential minted per role per brief. It tells
the spawner what the agent may do (tools, filesystem, network), for how long
(wall-clock, token, USD), and proves its own integrity (ed25519 signature).
Permits are the only safety boundary visible to the spawned container.

Permit *decision and integrity* are pure: `check_tool_call`,
`check_permit_scope`, the `PermitOverrides` narrowing, and signature
`verify` are I/O-free functions over the permit types and ride with them
in `orchestrator-types` — they decide and authenticate; they never
enforce. `verify` is also backend-neutral (every executor backend
authenticates a permit before launch), so it cannot live in any one
backend adapter — the kernel is its only correct home. Signing and key
management (`sign`, key generation/load, `mint_permit`) stay host-side:
they hold the private signing key and touch an RNG and disk, so they
remain with the host broker, not the kernel. Enforcement (killing the
container, brokering `tool_call` events) belongs to the host broker and
the execution context. The colocation follows the same rule as the
lifecycle FSM (`brief_lifecycle.md`, "Crate placement is deliberate"): a
pure algorithm lives with the types it judges; anything that touches a
socket, a clock, or a process does not enter the crate.

## ToolAllowlist

The list of tool symbols a permit authorizes. The permit broker intersects
this with `tool_call` events the agent emits on stdout; an event outside the
list kills the container. Declared on `AgentRole` as a baseline, narrowed
further per-brief via `PermitOverrides`.

## PermitScope

The list of capability scope strings (e.g. `fs:read:/workspace/**`,
`net:allow:api.x.ai`) attached to a permit. Declared on `AgentRole` as a
baseline, narrowed further per-brief via `PermitOverrides`.

`check_permit_scope` is the canonical resolver for the `fs:write:*` half of a
permit's scope — the single place that decides whether a write tool's target
path is in scope. An `fs:write:` entry ending in `/**` is a prefix glob: it
authorizes every path beneath the prefix (so `fs:write:/workspace/**` admits
`/workspace/crates/foo/src/bar.rs` and rejects `/etc/passwd`), while an entry
without the glob suffix authorizes only its exact literal path. The host broker
enforces this scope on the `tool_call` events it brokers, and the execution
context (the role-runner, landing in slice 2) calls `check_permit_scope` on
claude `Write`/`Edit` `tool_use` to enforce scope inline.

A code-authoring fleet role narrows its `fs:write:` baseline to the **code
surface** it owns and nothing else — the realization of *the fleet writes code,
the Captain authors the intent layer*. The coder's write scope authorizes
`crates/**`, the workspace-root `Cargo.toml`/`Cargo.lock`, and `specs/concepts/**`
(the one intent-layer path it touches, and only to *promote* a Captain-authored
draft alongside the new `pub` type it realizes — the heading⟷type co-land the
zero-baseline gate forces). It does **not** authorize `specs/drafts/`, `docs/`,
`.cfdb/queries/`, or `seed/`: those are Captain-owned, and an `fs:write` outside
scope kills the container. This is the enforcement boundary that prevents a coder
from blessing its own diff by editing the contract layer it is being checked
against — a spec-write boundary, not an etiquette. The residual `specs/concepts/`
write exists solely for verbatim draft-promotion; authoring novel concept prose
there to bless a diff is a coder overreach the promotion-verbatim rule forbids,
and the `specs/concepts/` content surface is fenced to that rule independently of
the path scope.

## WorkPermit

The signed permit document: ids for permit and agent, versioned references
to role and brief, allowlist, scope, budget ceilings (max tokens, max wall
seconds, max USD), issue and expiry timestamps, ed25519 signature. Verified
by the spawner — via the kernel's pure `permit::verify` — immediately before
the container is launched; handed to the container as part of the startup
JSON bundle. Construction is performed by `mint_permit` in `permit.rs`, which
the daemon's brief sequencer calls for each role spawn; the broker then signs
the returned permit before handing it to the spawner.
