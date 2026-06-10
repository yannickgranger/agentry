# Permits

The bounded context that owns *authorization*. A `WorkPermit` is a signed,
time-bounded, scope-bounded credential minted per role per brief. It tells
the spawner what the agent may do (tools, filesystem, network), for how long
(wall-clock, token, USD), and proves its own integrity (ed25519 signature).
Permits are the only safety boundary visible to the spawned container.

Permit *decision* is pure: `check_tool_call`, `check_permit_scope`, and
the `PermitOverrides` narrowing are I/O-free functions over the permit
types and ride with them in `orchestrator-types` — they decide; they
never enforce. Enforcement (killing the container, brokering `tool_call`
events) belongs to the host broker and the execution context. The
colocation follows the same rule as the lifecycle FSM
(`brief_lifecycle.md`, "Crate placement is deliberate"): a pure
algorithm lives with the types it judges; anything that touches a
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

## WorkPermit

The signed permit document: ids for permit and agent, versioned references
to role and brief, allowlist, scope, budget ceilings (max tokens, max wall
seconds, max USD), issue and expiry timestamps, ed25519 signature. Verified
by the spawner immediately before the container is launched; handed to the
container as part of the startup JSON bundle. Construction is performed by
`mint_permit` in `permit.rs`, which the daemon's brief sequencer calls for
each role spawn; the broker then signs the returned permit before handing it
to the spawner.
