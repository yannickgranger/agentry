# RFC — The ra-query sidecar: a per-brief semantic index for the toolchain-free coder

> Status: **DRAFT v3 — solo-Captain draft, grounded against develop (HEAD
> 2b0a6cfb), hardened by a three-agent design confrontation (v2) AND a
> six-agent dry-run-coder pass (v3 — one read-only coder per slice confronting
> implementability against the tree, no `TeamCreate`). Pending operator
> ratification before transcription.** 2026-06-09. Author: Captain.
> Surface: a new **streamable-HTTP** transport in `yg/ra-query` (tracked as
> ra-query#40, now split); agentry `McpServer` gains a remote (`type:http`)
> variant (`orchestrator-types`, `specs/concepts/registry.md ## McpServer`); the
> spawner gains a per-brief **auxiliary-container** spawn seam + a **net-new**
> per-brief config-URL injection (`orchestrator-runtime/src/spawner.rs`, invoked
> from `executor/localpodman.rs`); a loud-fail contract (**D1 only**) reconciling
> the **degrade-open** ra-query doctrine (`specs/concepts/ra_query.md`,
> `precommit_callers_gate.md`, `brief_retry_budget.md`) by consequent-rewrite
> (skip→InfraBlocker); the recon prompt gains a **prompt-only** reverse-cascade
> mandate (`agentry-role-runtime/src/prompt.rs`); the coder seed rewires its
> `mcp_servers` entry (`seed/roles/coder-claude-agentry-v1.json`). **Dropped as
> doctrine-blocked: the typed refactor-class predicate and the D2 mechanical
> recon-gate.**
>
> **v2→v3 — what the dry-run-coder pass forced (one read-only coder per slice
> confronting implementability; these are structural, not prose):**
> (a) **The refactor-class mechanical gate is doctrine-blocked.**
> `brief_contract.md:107-112` already declares "change-a-signature" a
> *compile-only carve-out* that recon/intake **cannot** detect by query — and
> `Citation` (`recon.rs:38`) carries no kind/provenance field, so a gate "reject
> a recon decision lacking `ra_query_callers` citations" is **inexpressible**.
> So v2's Slice D2 + typed refactor-class predicate are **dropped**: Slice E
> becomes a **prompt-only** coder mandate (the only doctrine-compatible form),
> and Slice D collapses to **D1 only** (InfraBlocker on a dead index).
> (b) **Slice A is a decision + 2–3 slices, not one brief.** ra-query's index is
> built *lazily per-project-root inside each call* — there is no server-scoped
> index, so a `Building/Ready/Failed` signal is a `RaContext` state machine.
> v3 sidesteps it: the sidecar serves **exactly one workspace** (the brief's), so
> eager-load it at `--bind` startup → "serving = ready". mcp-common has an
> *incompatible* private `handle_request` → transport lands **ra-query-local**,
> mcp-common factoring deferred. The HTTP dep must be **authorized** (ra-query's
> no-Cargo-churn invariant).
> (c) **Transport = streamable-HTTP (`type: "http"`), not SSE** — SSE is
> deprecated in the Claude Code MCP client. The remote entry schema is now
> **pinned** (was "unverified"): `{"type":"http","url":"http://<sidecar>:PORT/mcp"}`,
> discriminator = `type` (stdio = `{"type":"stdio","command":…}`); optional
> `alwaysLoad:true` forces tool registration at session start. Source:
> code.claude.com/docs/en/mcp-configuration.md.
> (d) **Slice C's `container_redis_url` "precedent" is a false analogy** — that
> is an `--env` flag; the MCP URL is a **JSON-config field**, so per-brief
> injection is a *net-new* mechanism (rewrite the materialized `claude.json`
> entry), and the 1:1 `BriefId→ContainerHandle` registry has **no slot** for a
> second container. The sidecar is a **long-running server** that does not exit
> with the coder → it leaks to the reaper timeout unless `dispatch` **explicitly
> kills** it after the write pass.
> (Retained from v1→v2: Slice D's infra-vs-quality split; the degrade-open
> doctrine **amendment as a consequent-rewrite** skip→InfraBlocker — *not* a
> retirement, since the sidecar can still fail; the one-container-per-agent spawn
> reality; the `materialize_mcp_config` name.)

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

### Slice A (upstream) — ra-query streamable-HTTP transport · ra-query#40

ra-query's MCP server speaks stdio only (`src/mcp/server.rs`). The dry-run coder
found this is **not one brief** — three decisions are entangled, and the
"readiness signal" is the bulk of the work, not the transport:

- **Index model.** ra-query has **no server-scoped index**: each `tools/call`
  resolves its own project root and lazily builds+caches an embedded-RA client
  on first touch (`tools.rs` `resolve_project` → `context.rs` `get_client` →
  `embedded.rs` synchronous `load_workspace_at`). A `Building/Ready/Failed`
  signal across roots would be a `RaContext` state machine. **v3 sidesteps it:**
  the sidecar serves **exactly one workspace** (the brief's), so `ra-query mcp
  --transport http --workspace /workspace --bind 0.0.0.0:PORT` **eager-loads that
  one workspace at startup** → "process serving on the port = index ready". No
  state machine; readiness collapses to "the port accepts connections." (Network
  mode must **require** `--workspace` — `resolve_project` defaults to
  `current_dir()`, which on a server would silently index the daemon's cwd.)
- **Transport = streamable-HTTP (`type: "http"`), not SSE.** SSE is deprecated
  in the Claude Code MCP client; HTTP is recommended (code.claude.com/docs/en/
  mcp-configuration.md). The same `handle_request(request, context, registry) ->
  JsonRpcResponse` core drives both — it is transport-agnostic; only the
  stdin/stdout loop is transport-specific.
- **mcp-common factoring is deferred.** mcp-common's `handle_request`/`McpHandler`
  is a *different, incompatible* surface ra-query does not use (it imports only
  types/consts), and it is a **separate repo** (a parallel PR + lockfile bump).
  v3 lands the transport **ra-query-local**; factoring into mcp-common is a later
  upstream brief, gated on first refactoring ra-query onto `McpHandler`.
- **The HTTP dep must be authorized.** No axum/hyper/tower in ra-query today, and
  ra-query/CLAUDE.md forbids unjustified `Cargo.toml` churn (the long `ra_ap_*`
  build cache). The brief explicitly authorizes the new HTTP dep (axum is the
  conventional SSE/streamable-HTTP choice) and accepts the one-time cache cost.

```
ra-query mcp                                                    # unchanged: stdio (IDE)
ra-query mcp --transport http --workspace /workspace --bind 0.0.0.0:PORT   # new
```

Suggested split (final AC in ra-query#40): **A0** = the prerequisite Captain
decision pinned above (repo scope, HTTP dep, eager-load readiness); **A1** = the
streamable-HTTP transport over the existing `handle_request` with eager
`--workspace` load. "Serving = ready" means the loud-fail consumer (Slice D1)
probes connectivity, not a status enum.

### Slice B — `McpServer` gains a remote variant · `specs/concepts/registry.md ## McpServer`

`McpServer` is stdio-only by construction today: `{name, command, args, env}`,
`#[serde(deny_unknown_fields)]`, deriving `JsonSchema`, documented as "one stdio
subprocess the claude process connects to" (`orchestrator-types/src/role.rs:105-118`).
It must grow a way to express a **remote URL server** distinct from a launched
subprocess. Final shape is resolved by `specs/dialect.md`, not this RFC, but the
confrontation pass surfaced two real constraints the shape must thread:

- **The remote-entry schema is now PINNED** (was "unverified" in v2; resolved
  against the Claude Code docs, code.claude.com/docs/en/mcp-configuration.md).
  The claude `mcpServers` entry for a remote server is
  `{"type": "http", "url": "http://<sidecar>:PORT/mcp"}` — `type` is the
  **discriminator** (stdio is `{"type": "stdio", "command": …}`); SSE
  (`type:"sse"`) is deprecated. Optional `headers`, `timeout`, and
  **`alwaysLoad: true`** (force tool registration at session start rather than
  deferring) are available; no auth is needed on the internal `agentry-net`.
  Because claude's own wire shape already uses a `type` discriminator, aligning
  `McpServer`'s serialized form to `{type: stdio|http, …}` minimizes the
  materializer transform.
- **`deny_unknown_fields` + backward-compat with existing stdio seed JSON.**
  Every current seed entry is `{name, command, args}` with **no `type` key**. A
  `#[serde(tag = "type")]` enum injects a required discriminant that breaks every
  existing stdio entry unless the stdio variant defaults the tag; an optional
  `url` + validator keeps the flat struct but the "`url` xor `command`" mutual
  exclusion is *not serde-expressible* and needs a hand-written validator. Either
  is viable; `specs/dialect.md` decides. The brief frames the *constraint* (old
  stdio JSON keeps deserializing; the xor is a validator), not the shape.
- **The materializer is `materialize_mcp_config`** (`spawner.rs:1863-1881`),
  rendering `{"mcpServers": {name: {command, args, env}}}` into
  `/run/agentry/claude.json` (copied to `/root/.claude.json`). It learns a
  `match` over the variant producing `{type:"http", url, …}` for the remote case.
  The `spawner_mcp_config.rs` tests hardcode the stdio shape and gain new
  remote-shape assertions. Second consumer to keep working: the dashboard
  round-trips `Vec<McpServer>` through serde (`orchestrator-dashboard/src/routes/
  views.rs`) — a tagged-enum wire change touches its textarea placeholder, an
  optional-field shape does not. (`merge_role_with_packs` passes `mcp_servers`
  through untouched.)

The spec owner is `specs/concepts/registry.md ## McpServer` — confirmed
**stdio-only prose today** (no transport/remote/url/sse wording). Because a new
top-level `pub` field/variant is involved, the concept-doc change is
hard-coupled to the type and lands **with** it in Slice B's PR (graph-specs
concept-equivalence). The new shape's `## McpServer` prose pre-exists in
`specs/drafts/` (no such draft exists yet — the Captain authors it in the
precursor transcription PR, §6 step 3) and the realizing slice promotes it.

### Slice C — per-brief sidecar spawn + URL injection · `spawner.rs` + `executor/localpodman.rs`

The confrontation pass found this is the **hardest** slice: agentry spawns
**exactly one container per agent** (a single `podman run` per `run_agent`,
`spawner.rs:248-266`, via `build_run_command`/`spawn_and_feed`), tracked in a
1:1 `HashMap<BriefId, ContainerHandle>` registry (`runtime_registry.rs:26`).
There is **no auxiliary-container seam today**. So Slice C is not "mirror
`apply_base_args`" — it adds a new, small auxiliary-container lifecycle:

- **Spawn (one place, once, before the pass loop):** `podman run --rm -i
  --network=agentry-net --name <per-brief-sidecar-name> --label agentry.brief=<id>
  -v <workspace>:/workspace:ro <rust-image> ra-query mcp --transport http
  --workspace /workspace --bind 0.0.0.0:PORT`. The `podman` literal MUST live in
  `spawner.rs` (a new `pub` fn) — `executor/localpodman.rs` is podman-literal-free
  by the `arch-ban-podman-outside-spawner` fence (`localpodman.rs:6-8`, `spawner.rs`
  is allowlisted). It is **invoked from `LocalPodmanExecutor::dispatch` between
  role-fetch and `plan_passes`** (`localpodman.rs:~298-327`) — that scope has the
  brief id, the workspace host path (`workspace::for_brief`), and `conn`. The
  `<rust-image>` is the reviewer image string `docker.io/library/rust:1.93`
  (`reviewer-mechanical-agentry-v1.json:6`) — reuse it, no new constant.
- **Sidecar handle lifecycle (a real new design, NOT covered by any abstraction).**
  The 1:1 `HashMap<BriefId, ContainerHandle>` registry (`runtime_registry.rs:26`)
  has **no slot for a second container** — the coder already occupies the brief's
  slot. The sidecar handle is held **locally in `dispatch`** for the brief's
  lifetime (a `let` binding spanning the pass loop), spawned once before recon and
  dropped after the write pass. (Reaper teardown does **not** rely on the registry
  — see below.)
- **Readiness before recon (= TCP connectivity, not a status enum).** recon is the
  *first* pass dispatched (`plan_passes` → recon → write, `localpodman.rs:78-96`);
  Slice C inserts a **spawn-then-await-port-accepting** step ahead of it. Because
  Slice A eager-loads the single workspace, "the port accepts a connection" ⟹
  index ready — `dispatch` probes the sidecar's `http://<name>:PORT/` (a `reqwest`
  blocking client is already a dep of `orchestrator-runtime`) with a bounded
  retry/timeout. No `Building/Ready/Failed` enum needed (that complexity was the
  v2 trap Slice A removed).
- **URL injection is a NET-NEW mechanism — NOT the `container_redis_url`
  precedent.** v2 called `container_redis_url` the "exact precedent"; the dry-run
  found that **false**: `container_redis_url` injects an `--env` flag
  (`AGENTRY_REDIS__URL=…`, `spawner.rs:1199-1214`), but the MCP server URL is a
  **JSON-config field** inside the materialized `claude.json`, not an env var.
  Injection therefore means the spawn path **rewrites the coder's `McpServer`
  entry** with the resolved per-brief URL before `materialize_mcp_config` renders
  it (or `materialize_mcp_config` takes the URL as a param) — there is **no
  existing per-brief MCP-config injection point**; Slice C builds it. The seed
  (Slice F) carries the remote entry with a placeholder the spawn path
  substitutes. No loopback, ever (`## Terminal rules`). Fixed port on a per-brief
  unique container name never collides across briefs.
- **Teardown — explicit kill on the NORMAL path; reaper only covers the timeout.**
  `ra-query mcp --transport http` is a **long-running server**: it does NOT exit
  when the coder finishes, so `--rm` alone does **not** reclaim it on success.
  `dispatch` MUST explicitly `podman kill <sidecar-name>` (or drop a kill-guard)
  after the write pass returns — using the locally-held handle. The reaper's
  label sweep (`reaper_redis.rs:415-426`, by `--label agentry.brief`, reading
  podman's own label index — so it reaches the registry-untracked sidecar) is the
  **timeout/abort** backstop only, not the happy-path teardown. The label is
  load-bearing for the backstop; the explicit kill is load-bearing for the happy
  path.

### Slice D — loud-fail contract (D1 only) · `agentry-role-runtime` + spec amendment

Today `status=pending` is silent: the tools are absent, the coder greps, and
nothing surfaces until a refactor dies the slow way. That silence is the bug.
v2 split this into D1 (infra) + D2 (quality gate). **The dry-run coder found D2
is doctrine-blocked and inexpressible — it is dropped** (the quality half lives
on as Slice E's prompt mandate). Slice D is now **D1 only.**

**D1 — index UNAVAILABLE → InfraBlocker.** The sidecar failed to start or its
port never came up. The coder cannot fix this; it is infrastructure. **Reuse the
channel:** `emit_infra_blocker` (`trace.rs:77`) → `EventKind::InfraBlocker
{detail}` (`event.rs:143`) — a free fn the runner already calls directly
(`claude.rs:230`, `ci_watcher_runner.rs:489`), routing to operator escalation,
budget-neutral, *aligned* with `INV-InfraBlockerNoBump` (`brief_retry_budget.md:
59-70`). Two detection paths, both viable (the dry-run confirmed):
- **Pre-flight (preferred):** `dispatch`'s readiness probe (Slice C) already
  knows if the sidecar's port is up; if not, emit `InfraBlocker` before the recon
  container starts. This is the runner emitting directly — no agent involvement.
- **Transcript-init scan (fallback):** claude's first emitted line is a
  `type:"system"` init carrying `mcp_servers:[{status}]` + the tool list. Note
  the existing `infra_blocker_signal` (`claude.rs:551`) fires **only on
  `type:"assistant"` lines**, so it does **not** see the init status — D1's scan
  is **net-new `system`-line parsing** in `stream_to_transcript`
  (`claude.rs:217-238`), not a reuse of that sentinel.
After Slice F the coder has no local `ra-query` binary, so `RaQueryClient::
is_available()` (`ra_query.rs:84`, a PATH-binary probe feeding `CoverageMetric`)
becomes always-false in the coder; the amendment scopes it to the legacy path
(below) — do not silently leave it misleading.

**Why D2 is dropped (doctrine + schema, both hard).** v2 wanted the recon gate to
*reject a refactor-class recon decision lacking `ra_query_callers` citations*. The
dry-run found this **cannot be built**:
- `brief_contract.md:107-112` already declares "change-a-signature" a
  **compile-only carve-out** — *not* daemon/recon-falsifiable by query, "proven
  only by the compiling verifier role." A mechanical recon gate on
  signature-change directly contradicts settled doctrine.
- `Citation` (`recon.rs:38`) is `{claim, file, line_start, line_end}` — **no
  kind/provenance**, so "this citation came from `ra_query_callers`" is
  *unrepresentable*. (`recon_gate.md`'s `#### Re-run-and-compare` pre-specs a
  future `query+captured_result` upgrade — the natural home — but it is
  unimplemented; D2 would depend on it.)
- `TaskShape` is not even threaded to the recon pass (`BriefContext`,
  `bundle.rs:109` carries no `kind`).
So the quality half is enforced where doctrine *allows* it: by the **prompt**
(Slice E, coder judgment) and ultimately by the **compiling verifier**
(`reviewer-mechanical` already catches the broken-cascade compile errors — the
slow path the working `ra_query_callers` now front-runs). No new gate.

**Spec amendment (consequent-rewrite, not retirement).** ra-query is spec'd
**degrade-open, `retire-when: never`** in three invariants
(`INV-ra_query-degrade-open` `ra_query.md`; the two precommit-gate invariants
`precommit_callers_gate.md`). The sidecar does **not** make ra-query infallible —
it can still fail to start or mis-serve — so degrade-open **cannot be retired**.
The amendment **rewrites its consequent**: where ra-query is unavailable, route
to **`InfraBlocker`** (loud, operator-escalated) instead of **silent skip**. The
invariant survives; its action changes. This is delicate `[enforced-by:]`-block
prose surgery, Captain-direct in the transcription PR (§6) — not a new opposing
spec (which graph-specs reads as split-brain). `INV-InfraBlockerNoBump` is
untouched (D1 already conforms).

### Slice E — recon prompt: reverse-cascade mandate (prompt-only) · `prompt.rs`

`build_recon_prompt` (`prompt.rs:351`) lists `rg`/`grep` **first** (line 379)
and frames `ra-query` callers generically — "resolve signatures and call sites"
(lines 381-382) — i.e. *forward* dependencies. It never mandates *reverse*
dependency enumeration: the callers of a signature the coder is about to
**change**. That is the exact gap that killed #1530, and the tool's absence
masked it.

The recon prompt must mandate: **for any verb that changes a signature or type,
enumerate every caller via `ra_query_callers` before scaffolding the write
pass** — bare `grep` is insufficient for cascade discovery and must not be the
primary tool for a signature/type change. (`build_coder_prompt` at line 240/326
carries the same forward-only framing; align it.)

This is **prompt-only — a coder-judgment instruction, not a mechanical gate**
(per the D2-dropped analysis above: signature-change is a compile-only carve-out
the recon gate cannot falsify). The dry-run constrains it:

- **No typed refactor-class predicate.** v2 proposed a new `TaskShape` variant +
  `required_anchor_kinds()` row; dropped. The signal "this verb changes a
  signature" is only knowable after the coder reads the tree (verbs carry intent +
  surface, never file:line — so `UPDATE <fn>` is indistinguishable from
  `CREATE <fn>` at the brief layer), and `brief_contract.md:107-112` already
  classifies it compile-only. So the mandate is phrased as a **conditional the
  coder evaluates** ("*if your change alters an existing signature/type, you MUST
  `ra_query_callers` it first*"), not a brief-declared class.
- **Snapshot tests.** `coder_helpers.rs:74-98` substring-asserts prompt anchors;
  the slice adds an assert pinning the new mandate phrase so it cannot silently
  regress.
- **Adjacent prior art — do not split-brain.** `ra_query_callers_count_at` /
  `run_pre_commit_callers_gate` (`coder_claude_runner.rs:901,923`) counts callers
  of *newly-added* pub items (orphan/dead-pub gate) — the *inverse* direction.
  Slice E is a prompt mandate, not a gate; it must not reuse that gate, but both
  share the one `ra_query_callers` surface.
- **`alwaysLoad: true`** on the remote entry (Slice B) helps the mandate land: it
  forces the `ra_query_*` tools to register at session start rather than deferring
  behind tool-search, so the coder is reliably *offered* callers during recon.

### Slice F — coder seed rewire · `coder-claude-agentry-v1.json`

The seed's `mcp_servers` entry for ra-query moves from the stdio
`{command: /usr/local/bin/ra-query, args: [mcp]}` form to the remote
`{type:"http", url:<placeholder>, alwaysLoad:true}` form (Slice B), and the
`${HOME}/.local/bin/ra-query` mount + the `mcp` stdio invocation are dropped —
ra-query no longer runs *in* the coder. **Hard-blocked on B and C:** the remote
shape does not exist until Slice B, and (unlike `container_redis_url`, which is a
*static seed literal* the spawner merely reads into an env var) there is **no
precedent** for the spawner substituting a per-brief value into an `McpServer`
config field — Slice C builds that injection point. So Slice F's seed carries a
**placeholder URL** that the Slice-C spawn path rewrites per brief; what the
placeholder is (empty string, a `${SIDECAR_URL}` sentinel) is decided in C. F is
a leaf and lands last. Seed edits also need `just reseed` + redeploy (the
seed↔runtime drift scar).

## 5. The three problems, mapped

From the root-cause session, the three problems and their owning slices:

- **P1 — the coder defaults to bare grep when cfdb / graph-specs / ra-query
  exist for this.** Slice E (recon mandate) + Slice D (loud-fail). Sharper data
  from transcripts: #1530 used `grep×11, cfdb×0, graph-specs×0, ra-query×0`;
  #948a used `grep×41, cfdb×5, graph-specs×0, ra-query×0`. cfdb *is* reachable
  (CLI via `extra_bootstrap`) but used inconsistently and **never** on the
  refactor where it mattered; its `CALLS`-edge caller
  query returned empty in the prior session's check, so it is **not** a callers
  substitute today (verify before relying on it either way). graph-specs appears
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

1. **This RFC** ratified (two confrontation rounds done — design-lens v2 +
   dry-run-coder v3; operator ratification pending).
2. **Slice A** (ra-query#40, now split A0/A1) lands first — it gates B–F.
   Dispatched on `yg/ra-query` (its own topology), not the agentry fleet. A0 is
   the Captain decision (repo scope = ra-query-local; HTTP dep authorized;
   readiness = eager-load single workspace, "serving = ready"); A1 is the
   streamable-HTTP transport.
3. Captain **transcribes** (precursor agentry-self PR — Captain-direct, the
   spec/doctrine layer is not delegable to the fleet):
   - the `McpServer` remote (`type:http`) shape into `specs/concepts/registry.md
     ## McpServer`. If the dialect picks an **optional `url` field** it is
     invisible to the graph-specs rust reader (prose-only, lands in-slice); if it
     picks a **new top-level enum**, pre-stage the `## McpServer` prose in
     `specs/drafts/` (none exists yet) so Slice B promotes it with the type.
   - the **degrade-open consequent-rewrite** in `ra_query.md` +
     `precommit_callers_gate.md` — preserve the `retire-when: never` invariants,
     change their *action* from silent-skip to `InfraBlocker` where ra-query is
     unavailable (the sidecar can still fail, so degrade-open is NOT retired).
4. **Slices B–F** dispatched as agentry-self code briefs against the pre-existing
   spec. **B** (type + `materialize_mcp_config` `type:http` render + spec; the
   claude remote-entry schema is **pinned**, no validate-against-claude unknown
   remains) → **C** (aux-container spawn fn in `spawner.rs` invoked from
   `dispatch` + TCP readiness probe + net-new per-brief config-URL injection +
   locally-held handle + explicit happy-path kill) → **D1** (runner emits
   `InfraBlocker` on a dead sidecar; net-new `system`-init scan or pre-flight
   probe) → **E** (prompt-only reverse-cascade mandate + snapshot assert) → **F**
   (seed rewire). Dependencies: C ⟸ A+B; D1 ⟸ A+C; E and F are leaves (F ⟸ B+C
   shape). **No typed refactor-class predicate, no D2 gate** (dropped,
   §4 Slice D).
5. `redeploy_required` on the daemon/spawner/runner-touching slices (B, C, D, F);
   operator runs `just redeploy`.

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
- It does **not** add a mechanical refactor-class recon gate (D2) or a typed
  refactor-class `TaskShape` predicate — both contradict the compile-only
  carve-out (`brief_contract.md:107-112`); the quality half is prompt + the
  existing compiling verifier.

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

## 10. Open questions (for operator ratification)

The two confrontation rounds closed most of v2's open questions: the claude
remote-entry schema is now **pinned** (`{type:http,url}`, §4 Slice B); the
transport is **streamable-HTTP** (SSE deprecated); the spawn seam, handle
lifecycle, teardown, and readiness model are **decided** (§4 Slice C, A); the
typed refactor-class predicate + D2 gate are **dropped** (doctrine-blocked). What
remains is genuinely the operator's:

- **Ratify the v3 rescope.** The biggest change from v2: the "loud-fail
  refactor-class gate" pillar collapsed to **D1 (InfraBlocker) + E (prompt-only)**
  because signature-change is a compile-only carve-out the recon gate cannot
  falsify (`brief_contract.md:107-112`). Confirm this is acceptable — i.e. the
  quality half rests on the prompt + the compiling verifier, not a new gate. (The
  alternative — overturning the carve-out + adding `Citation` provenance — is its
  own RFC and a much larger surface; not recommended.)
- **`McpServer` shape** (tagged `type` enum vs optional `url` + validator): both
  thread `deny_unknown_fields` + stdio-JSON backward-compat (§4 Slice B);
  `specs/dialect.md` resolves it. The choice also decides whether Slice B's spec
  change is prose-only (optional field) or needs a `specs/drafts/` precursor (new
  enum) — §6 step 3. Mechanism, flagged because it changes the precursor.
- **Cost / scope-to-refactor.** One extra `rust:1.93` container per brief (image
  pull is cached; the eager workspace index-build is the cost). Since the
  refactor-class signal is now coder-judgment (no brief-declared class), the
  sidecar likely runs for **every** coder brief, not just refactors. Accept that,
  or add a coarse opt-in (e.g. a brief flag) — evaluate against measured
  index-build time on a real workspace.
- **Slice A repo scope confirmation.** v3 lands the transport ra-query-local and
  **defers** the mcp-common factoring (incompatible `handle_request` + separate
  repo). Confirm mcp-common reuse is a later upstream brief, not in-scope now.

**Was a TeamCreate council needed?** No — the contested fork (sidecar vs
host-daemon) was operator-decided; the remainder is mechanism + spec-resolvable
shape, and councils are not for implementation detail (the patience scar). The
read-only confrontation pass is the right hardening tool here; a council is
warranted only if operator ratification surfaces a genuine design fork this draft
missed.
