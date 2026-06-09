# RFC — The ra-query sidecar: a per-brief semantic index for the toolchain-free coder

> Status: **DRAFT v1 — solo-Captain draft, grounded against the develop tree
> (HEAD 2b0a6cfb). Pending dry-run confrontation + operator ratification before
> transcription.** 2026-06-09. Author: Captain.
> Surface: a new network transport in `yg/ra-query` (tracked as ra-query#40);
> agentry `McpServer` gains a remote variant (`orchestrator-types`,
> `specs/concepts/registry.md ## McpServer`); the spawner gains per-brief
> sidecar spawn + URL injection (`orchestrator-runtime/src/spawner.rs`); a
> loud-fail contract on a dead index (`agentry-role-runtime`); the recon prompt
> gains a reverse-cascade mandate (`agentry-role-runtime/src/prompt.rs`); the
> coder seed rewires its `mcp_servers` entry (`seed/roles/coder-claude-agentry-v1.json`).

## 0. One-paragraph statement

The coder agent has **no working semantic index**. ra-query's MCP server is
wired into the coder container as a local stdio subprocess, but ra-query's
embedded rust-analyzer needs a Rust toolchain to load the workspace, and the
coder container is deliberately toolchain-free. The server hangs
`status=pending`, the claude MCP client never registers any `ra_query_*` tool,
and the coder silently degrades to bare `grep` — which cannot see semantic call
edges. Reverse-dependency cascades during refactors are therefore invisible,
and large refactors die the slow way (one compile-error batch per attempt until
budget exhaustion). This RFC moves the index **out of the coder** into a
**per-brief ra-query sidecar container** on a Rust image, reachable over the
network on `agentry-net`. The coder stays toolchain-free; it gains a real
`ra_query_callers`. A loud-fail contract makes a dead index a hard signal
instead of a silent grep fallback.

## 1. The proven root-cause chain

Authoritative evidence: agentry session `coder-semantic-index-dead-ROOTCAUSE`;
coder transcripts `brf_work_1530_forge_port_extraction_v1.coder.jsonl` and
`brf_work_948a_ops_dispatcher_selection_v3.coder.jsonl` (init line:
29 tools, **zero `mcp__ra-query__*`**, `mcp_servers: [{name: ra-query,
status: pending}]`).

1. The coder image is `docker.io/library/debian:trixie-slim` with
   `binaries: [git, curl, ca-certificates]` and **no Rust toolchain**
   (`seed/roles/coder-claude-agentry-v1.json:7,11-15`). This is a **hard
   constraint, not an oversight**: a coder with `cargo` oracle-polls the
   compiler as a discovery tool and leaks a multi-GB `target/` per brief per
   role (the qbot/#1270 / 1.9T host-leak scar). Compilation belongs to the
   verifier tier (`reviewer-mechanical-agentry`, rust image, once per brief).
2. ra-query's MCP server is wired as a **local stdio subprocess**:
   `mcp_servers: [{name: ra-query, command: /usr/local/bin/ra-query,
   args: [mcp]}]` (same seed, lines 16-24). `ra-query`'s `src/mcp/server.rs`
   is **stdio-only** — "Handles JSON-RPC communication over stdin/stdout."
3. The `embedded-ra` backend loads the workspace via `load_workspace_at` with
   `CargoConfig { sysroot: RustLibSource::Discover }` (`ra-query`
   `src/embedded.rs`) — which shells `cargo metadata` and discovers the sysroot
   from the active toolchain. **Both need a toolchain in the same container.**
4. No toolchain → the server cannot initialize → it stays `status=pending` →
   the claude MCP client never registers the `ra_query_*` tools (the seed's
   `allowed_tools` lists them at lines 30-37, but an unregistered server's
   tools never appear).
5. The coder silently falls back to bare `grep`. On #1530 the coder did a
   **thorough** grep discovery (`grep -rn forge_client` across crates, even
   opened `brief_sequencer.rs`) but `grep` is text: it cannot resolve the
   semantic caller `setup_brief(conn, brief, cfg, &reqwest::Client::new())` —
   that call site shares no token with the signature it breaks.
   `ra_query_callers` would have surfaced it.
6. Missing the reverse cascade, the coder ships a partial change;
   `reviewer-mechanical` reveals compile errors one batch per attempt; three
   attempts exhaust the budget. #1530 was aborted here.

**The diagnosis is not transport-degradation tolerance — it is a category
mismatch.** The semantic index *requires* a toolchain; the coder *forbids*
one. They cannot share a container. They must be split across the network.

## 2. The constraint that forces the shape

Two invariants are non-negotiable and bound every option:

- **INV-1 — the coder is toolchain-free.** Never give the coder a Rust
  compiler. (#1270; `## Coders read code; they do not compile`.)
- **INV-2 — no shared mutable index cache that outlives a brief.** A
  multi-tenant index keyed by `(brief, SHA, tree)` rots; agentry already wears
  the daemon-cfdb-cache-staleness scar (#620), where intake rejected briefs
  against a stale `/var/lib/agentry/cfdb/<slug>/`.

Any fix that keeps the index in the coder violates INV-1. Any fix that serves
the index from a long-lived shared host daemon risks INV-2.

## 3. Decision

**Run ra-query's MCP server as a per-brief sidecar container.**

- **Image:** the reviewer Rust image (toolchain present; ra-query already
  builds and runs there via `just ra-query-binary`, with matching glibc — a
  host-built ra-query fails `GLIBC_2.43 not found` in `debian-slim`).
- **Lifecycle:** spawned per brief, coupled to the coder's lifetime; torn down
  with the brief. No state survives the brief (satisfies INV-2).
- **Network:** joins `agentry-net` under a per-brief container name, reachable
  by name — exactly the "future per-brief services" the spawner's
  `apply_base_args` comment already anticipates
  (`spawner.rs:1050-1052`).
- **Mount:** the brief workspace bind-mounted **read-only** (the sidecar reads
  and indexes; it never writes).
- **Transport:** ra-query serves its MCP over a **network transport** (ra-query
  is stdio-only today → upstream dependency, ra-query#40).
- **Coder:** stays `debian:trixie-slim`, toolchain-free (INV-1). Its
  `mcp_servers` entry for ra-query is rewritten from a stdio `{command, args}`
  to a remote `{url}` pointing at the sidecar.

### Why sidecar over a host-resident daemon

A host daemon would index once and serve many briefs — cheaper, but it
re-creates a shared mutable cache over `(brief, SHA, tree)` and walks straight
into INV-2 (#620). The per-brief sidecar has **no shared state to rot**: it
indexes one workspace at one SHA, serves one coder, and dies. It fits the
existing per-brief container lifecycle the spawner already manages, and reuses
the reviewer image where ra-query already runs. The operator leaned sidecar;
this RFC adopts it. (Alternatives in §9.)

## 4. Architecture — the slices

The fix spans two repos and lands as ordered slices. Slice A is upstream and
gates everything else.

### Slice A (upstream) — ra-query network transport · ra-query#40

ra-query's MCP server speaks stdio only. `handle_request(request, context,
registry) -> JsonRpcResponse` (`src/mcp/server.rs`) is already
transport-agnostic; only the stdin/stdout loop is transport-specific. Add a
network transport (SSE or MCP "streamable HTTP") selectable by flag, default
unchanged:

```
ra-query mcp                                       # unchanged: stdio (IDE plugins)
ra-query mcp --transport sse --bind 0.0.0.0:PORT   # new: network
```

Prefer factoring the transport into `yg/mcp-common` (reusable across every yg
MCP server). The transport MUST expose a **readiness signal** (index loaded vs
building vs failed) — this is what Slice D's loud-fail contract consumes.
Full AC in ra-query#40.

### Slice B — `McpServer` gains a remote variant · `specs/concepts/registry.md ## McpServer`

`McpServer` is stdio-only by construction today: `{name, command, args, env}`,
documented as "one stdio subprocess the claude process connects to"
(`orchestrator-types/src/role.rs:91-118`). It must grow a way to express a
**remote URL server** distinct from a launched subprocess. Shape (final form
resolved by `specs/dialect.md`, not this RFC — likely an enum over
`Stdio { command, args, env }` vs `Remote { url, transport }`, or an optional
`url` that makes `command` mutually exclusive). `materialize_ln` (which renders
`{"mcpServers": {name: {command, args, env}}}` into `/run/agentry/claude.json`)
learns to render the remote form as the URL entry the claude MCP client
expects (`{"type": "sse"|"http", "url": ...}`).

The spec owner is `specs/concepts/registry.md ## McpServer`. Because a new
top-level `pub` field/variant is involved, the concept-doc change lands **with**
the type in Slice B's PR (graph-specs concept-equivalence; a new `pub` shape and
its `##` prose are hard-coupled). Any new top-level `pub` type pre-exists in
`specs/drafts/` and is promoted by the realizing slice.

### Slice C — per-brief sidecar spawn + URL injection · `spawner.rs`

The daemon, when dispatching a coder for a brief, also spawns the ra-query
sidecar:

- `podman run --rm -i --network=agentry-net --name <per-brief-sidecar-name>
  --label agentry.brief=<id> -v <workspace>:/workspace:ro <reviewer-image>
  ra-query mcp --transport sse --bind 0.0.0.0:PORT` — mirroring
  `apply_base_args` (`spawner.rs:1042-1063`).
- The sidecar's resolved URL (`http://<sidecar-name>:PORT/...`) is **injected
  into the coder's `McpServer` entry at spawn**, exactly as
  `container_redis_url` is injected today as a per-role network override
  (`role.container_redis_url`, `role.rs:288`; injection at
  `spawner.rs:1184-1214`). The seed declares intent; the spawner resolves the
  per-brief address. No loopback, ever (`## Terminal rules`).

The sidecar is **coupled to the coder lifecycle** — spawned before the coder's
recon pass (the index must be ready when recon runs), torn down with the brief.

### Slice D — loud-fail contract · `agentry-role-runtime`

Today `status=pending` is silent: the tools are absent, the coder greps, and
nothing surfaces until a refactor dies the slow way. That silence is the bug.

- The runner MUST treat a sidecar whose index is not `ready` (Slice A's
  readiness signal) as a **hard signal**, surfaced in the trace stream — not an
  empty tool list the coder routes around.
- For **refactor-class** briefs (any verb that CHANGES a signature or type —
  see Slice E), a dead index MUST NOT silently degrade to grep. The brief
  blocks/reworks with a structured cause rather than shipping a partial cascade.
  (This is the same "silent elide is a bug" principle as the intake fences —
  `feedback_brief_intake_fences`.)

### Slice E — recon prompt: reverse-cascade mandate · `prompt.rs`

`build_recon_prompt` (`prompt.rs:351`) lists `rg`/`grep` **first** (line 379)
and frames `ra-query` callers generically — "resolve signatures and call sites"
(lines 381-382) — i.e. *forward* dependencies (APIs the coder will call). It
never mandates *reverse* dependency enumeration: the callers of a signature the
coder is about to **change**. That is the exact gap that killed #1530, and the
tool's absence masked it.

The recon prompt must mandate: **for any verb that changes a signature or type,
enumerate every caller via `ra_query_callers` before scaffolding the write
pass** — bare `grep` is insufficient for cascade discovery and must not be the
primary tool for a signature/type change. (`build_coder_prompt` at line 240/326
carries a parallel forward-only framing; align it.)

### Slice F — coder seed rewire · `coder-claude-agentry-v1.json`

The seed's `mcp_servers` entry for ra-query moves from the stdio
`{command: /usr/local/bin/ra-query, args: [mcp]}` form to the remote form
(Slice B), with the URL resolved by the spawner at dispatch (Slice C). The
`${HOME}/.local/bin/ra-query` mount and the `mcp` stdio invocation are dropped
from the coder; ra-query no longer runs *in* the coder.

## 5. The three problems, mapped

From the root-cause session, the three problems and their owning slices:

- **P1 — the coder defaults to bare grep when cfdb / graph-specs / ra-query
  exist for this.** Slice E (recon mandate) + Slice D (loud-fail). Sharper data
  from transcripts: #1530 used `grep×11, cfdb×0, graph-specs×0, ra-query×0`;
  #948a used `grep×41, cfdb×5, graph-specs×0, ra-query×0`. cfdb *is* reachable
  (CLI via `extra_bootstrap`) but used inconsistently and **never** on the
  refactor where it mattered; its `CALLS` edge is a Phase-A stub (returns
  empty) so it is **not** a callers substitute today. graph-specs appears
  unused. The recon mandate addresses tool *selection*; the sidecar addresses
  tool *availability*.
- **P2 — make the tools AVAILABLE.** Slices A + B + C + F — the core build:
  sidecar + network transport + seed rewire so `mcp_servers status=connected`
  and `mcp__ra-query__*` appear in the coder's tool list.
- **P3 — make the tools DELIVER for big refactors.** `ra_query_callers`
  (reverse cascade) is the payload (ra-query#10, shipped). Consider
  `ra_query_rename_impact` (ra-query EPIC #8). cfdb `CALLS` is a stub — do not
  rely on it for callers.

## 6. Sequencing

Per the RFC → spec → code pipeline (`## Captain role`):

1. **This RFC** ratified (dry-run confrontation + operator).
2. **Slice A** (ra-query#40) lands first — it gates B–F; nothing agentry-side
   works without a network-served ra-query. Dispatched on `yg/ra-query` (its
   own topology), not the agentry self-host fleet.
3. Captain **transcribes** the `McpServer` remote-variant prose into
   `specs/concepts/registry.md ## McpServer` (precursor agentry-self PR; the new
   `pub` shape's `##` heading lands with the type in Slice B).
4. **Slices B–F** dispatched as agentry-self code briefs against the
   pre-existing spec. B (type + spec) → C (spawn) → D (loud-fail) → E (prompt) →
   F (seed). C depends on B; D depends on A's readiness signal; E and F are
   independent leaves.
5. `redeploy_required` on the daemon/spawner/runner-touching slices; operator
   runs `just redeploy`.

## 7. Validation

Re-dispatch **#1530** (ForgePort clean-arch extraction) as the validation case
once A–F land. The brief design is sound (ForgePort trait + ReqwestForgeAdapter
+ DI through `DaemonAdapters`); it died solely on the dead index. With a working
`ra_query_callers`, the coder's recon pass should enumerate the full reverse
cascade — `brief_sequencer.rs` (the `forge_client: reqwest::Client` field at
`:361`, doc'd as sharing the daemon-level pool, threaded through ~7 sites with
an `Arc`-forcing `.clone()`), the `reqwest::Client::new()` test callers, and
the separate `reqwest::blocking::Client` in `captain_freshness.rs:344`
(distinct client, out of scope) — in one pass,
instead of discovering it one compile-error batch at a time.

**Success signal:** the #1530 coder transcript shows `mcp_servers:
[{ra-query, status: connected}]`, non-zero `mcp__ra-query__ra_query_callers`
tool_use count, and a recon decision citing the reverse-cascade call sites
ahead of the write pass.

## 8. What this RFC does NOT do

- It does **not** give the coder a toolchain (INV-1).
- It does **not** introduce a shared/long-lived index cache (INV-2).
- It does **not** change `reviewer-mechanical`'s once-per-brief compile (the
  verifier tier still owns compilation).
- It does **not** redesign cfdb's `CALLS` edge (a separate effort; noted only
  because it is not a callers substitute today).

## 9. Alternatives considered

- **Host-resident ra-query daemon (shared index).** Cheaper indexing, but
  re-creates the #620 stale-cache class (INV-2). Rejected.
- **Bake a toolchain into the coder image.** Violates INV-1 directly; brings
  back the `target/` leak and compile-as-exploration. Rejected.
- **Thin stdio relay in the coder forwarding to a remote ra-query.** Keeps
  `McpServer` stdio-shaped (no Slice B), but adds a bespoke relay binary to
  maintain inside the coder and a second hop to debug. Less durable than a
  first-class remote `McpServer` variant. Rejected.
- **Wait for ra-query to serve toolchain-free (no `cargo metadata`).** Would
  remove the need for a Rust-image sidecar, but ra-query's embedded backend
  fundamentally needs sysroot + crate graph; this is a years-deep
  rust-analyzer dependency, not a flag. Out of scope.

## 10. Open questions (for confrontation / council)

- **Transport choice** (SSE vs streamable-HTTP): defer to ra-query#40 +
  what the claude MCP client supports cleanly. Not contested design; mechanism.
- **Sidecar readiness gating:** does the spawner block the coder's recon until
  the sidecar reports `ready`, or does the runner poll the readiness signal and
  block at first tool use? The former is simpler and matches "index must be
  ready when recon runs" (§4 Slice C); confirm against spawn ordering.
- **Port allocation:** fixed port on a per-brief-named container (names are
  unique, so a fixed port collides only within a container, never across) vs
  dynamic. Fixed is simpler; confirm no two sidecars share a container.
- **Cost:** one extra Rust-image container per brief (index build time + memory).
  Acceptable for refactor-class briefs; evaluate whether non-refactor briefs
  (no signature/type change) should skip the sidecar entirely to save the cost.
