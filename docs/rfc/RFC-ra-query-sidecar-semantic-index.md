# RFC — The ra-query sidecar: a per-brief semantic index for the toolchain-free coder

> Status: **DRAFT v2 — solo-Captain draft, grounded against develop (HEAD
> 2b0a6cfb) and hardened by a three-agent read-only confrontation pass against
> the tree (no `TeamCreate`). Pending operator ratification before
> transcription.** 2026-06-09. Author: Captain.
> Surface: a new network transport in `yg/ra-query` (tracked as ra-query#40);
> agentry `McpServer` gains a remote variant (`orchestrator-types`,
> `specs/concepts/registry.md ## McpServer`); the spawner gains a per-brief
> **auxiliary-container** spawn seam + URL injection
> (`orchestrator-runtime/src/spawner.rs`, invoked from
> `executor/localpodman.rs`); a loud-fail contract reconciling the **degrade-open**
> ra-query doctrine (`specs/concepts/ra_query.md`, `precommit_callers_gate.md`,
> `brief_retry_budget.md`); the recon prompt gains a reverse-cascade mandate
> (`agentry-role-runtime/src/prompt.rs`) + a refactor-class predicate
> (`brief_classification.md`); the coder seed rewires its `mcp_servers` entry
> (`seed/roles/coder-claude-agentry-v1.json`).
>
> **v1→v2 — what the confrontation pass corrected (facts the tree forced):**
> (a) Slice D's v1 "dead index MUST block/rework" **conflated two failures** —
> index *unavailable* (infra → reuse the existing `InfraBlocker` channel →
> operator escalation, budget-neutral, which *aligns* with `INV-InfraBlockerNoBump`
> rather than contradicting it) vs index *available but coder grepped anyway*
> (quality → reuse `surface_recon_block` → coder rework). v2 splits them.
> (b) The ra-query bounded context is doctrinally **degrade-open, marked
> `retire-when: never`** in three specs; v2 reframes the loud-fail as a
> **doctrine amendment** (the sidecar makes ra-query *guaranteed*, so "absent →
> skip" no longer holds), not a new spec laid alongside.
> (c) The spawner is **one-container-per-agent** with no auxiliary seam and recon
> is the *first* dispatched pass; v2 reframes Slice C around a new spawn seam +
> a pre-recon readiness node (not "mirror `apply_base_args`").
> (d) The materializer is `materialize_mcp_config`, not `materialize_ln`; the
> `deny_unknown_fields` + url-xor-command constraint and the **unverified**
> claude remote-entry schema are now called out in Slice B.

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
`#[serde(deny_unknown_fields)]`, deriving `JsonSchema`, documented as "one stdio
subprocess the claude process connects to" (`orchestrator-types/src/role.rs:105-118`).
It must grow a way to express a **remote URL server** distinct from a launched
subprocess. Final shape is resolved by `specs/dialect.md`, not this RFC, but the
confrontation pass surfaced two real constraints the shape must thread:

- **`deny_unknown_fields` + backward-compat with existing stdio seed JSON.**
  Every current seed entry is `{name, command, args}`. An internally-tagged enum
  (`#[serde(tag = "kind")]`) injects a required discriminant key that breaks
  every existing stdio entry unless the stdio variant is the untagged/default
  case. An optional `url` (`#[serde(default)]`) deserializes old JSON fine, but
  the **mutual exclusion** ("`url` xor `command`") is *not expressible in serde
  attributes alone* — it needs a hand-written `Deserialize` or a post-deserialize
  validator. Either shape is viable; neither is free.
- **The materializer is `materialize_mcp_config`** (`spawner.rs:1863-1881`),
  which renders `{"mcpServers": {name: {command, args, env}}}` into
  `/run/agentry/claude.json` (bind-mounted, copied to `/root/.claude.json`). It
  learns a `match` over the variant producing the remote URL entry instead of
  the stdio entry. **The remote-entry schema is an unverified external
  assumption:** the claude CLI's `mcpServers` accepting `{"type": "sse"|"http",
  "url": ...}` is asserted by this RFC but pinned by **no in-repo test or doc** —
  the existing `spawner_mcp_config.rs` tests hardcode the stdio
  `{command,args,env}` shape and must be extended. A wrong remote-entry shape
  **fails silently** (claude ignores/errors the entry — the same 0-tool class as
  `status=pending`). Slice B/C MUST validate the remote shape against a real
  claude client before relying on it. Second consumer to keep working: the
  dashboard round-trips `Vec<McpServer>` through serde (`orchestrator-dashboard/
  src/routes/views.rs`).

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

- **Spawn:** `podman run --rm -i --network=agentry-net --name
  <per-brief-sidecar-name> --label agentry.brief=<id> -v <workspace>:/workspace:ro
  <reviewer-image> ra-query mcp --transport sse --bind 0.0.0.0:PORT`. The
  `podman` literal MUST live in `spawner.rs` — `executor/localpodman.rs` is
  deliberately podman-literal-free (the `arch-ban-podman-outside-spawner` fence,
  `localpodman.rs:6-8`). So the new `pub` spawn fn is `spawner.rs`-resident and
  **invoked from** `LocalPodmanExecutor::dispatch` (`localpodman.rs:327-368`),
  before the pass loop.
- **Readiness before recon:** recon is the *first* pass dispatched
  (`plan_passes` → recon → write, `localpodman.rs:78-96`); there is no pre-pass
  node today. Slice C inserts a **spawn-sidecar-then-await-index-ready** step
  ahead of the recon container, consuming Slice A's readiness signal. The index
  must be loaded when recon runs — recon is exactly where `ra_query_callers`
  matters.
- **URL injection:** the sidecar's resolved URL (`http://<sidecar-name>:PORT/...`)
  is injected into the coder's remote `McpServer` entry at spawn — the **exact
  precedent** of `container_redis_url` (`role.rs:288`), a per-role network
  override the spawner resolves and injects. The seed declares intent (a remote
  ra-query); the spawner resolves the per-brief address. No loopback, ever
  (`## Terminal rules`). Port: a fixed port on a per-brief-unique container name
  never collides across briefs (names are unique); confirm no two sidecars share
  a container.
- **Teardown:** the sidecar carries `--label agentry.brief=<id>` so the existing
  reaper sweeps it (`reaper_redis.rs:415-473` kills by that label; `just
  dev-down` likewise). `--rm` self-removes on exit. **Without the brief label it
  would leak** until `dev-down` — the label is load-bearing. The reaper's
  wall-clock timeout co-kills the coder and its sidecar, which is correct: they
  are one unit of work.

### Slice D — loud-fail contract · `agentry-role-runtime` + spec amendments

Today `status=pending` is silent: the tools are absent, the coder greps, and
nothing surfaces until a refactor dies the slow way. That silence is the bug.
The confrontation pass corrected a v1 conflation — there are **two distinct
failures**, with **two distinct existing mechanisms to reuse**:

**D1 — index UNAVAILABLE (infra).** The sidecar failed to start, or its index
never reached `ready`. The coder cannot fix this; it is infrastructure. **Reuse
the existing channel:** the `<<AGENTRY_INFRA_BLOCKER>>` sentinel →
`infra_blocker_signal` (`claude.rs:551`) → `emit_infra_blocker` (`trace.rs:77`)
→ `EventKind::InfraBlocker { detail }` (`event.rs:143`). This routes to
**operator escalation and is budget-neutral** — which *aligns* with
`INV-InfraBlockerNoBump` (`brief_retry_budget.md:59-70`), it does not contradict
it. What changes is **detection**: there is no runtime check today that the MCP
server actually registered (`RaQueryClient::is_available()` probes the *local
binary*, not the sidecar's network index-readiness). Slice D adds the runner-side
readiness probe and emits `InfraBlocker` when the sidecar is not `ready`, so a
dead index escalates loudly instead of degrading to silent grep.

**D2 — index AVAILABLE but the coder grepped a signature change anyway
(quality).** This *is* a coder-correctable failure. **Reuse the terminal
block-to-rework pattern:** `recon_decision_gate` → `surface_recon_block`
(`localpodman.rs:147,225`) already builds a `Blocker` `ReviewFinding` +
`Verdict::ReworkNeeded` and emits a `spawned`+`Done{ReworkNeeded}` pair so the
brief "neither hangs nor silent-ships." For a **refactor-class** brief (Slice E's
predicate), the recon gate rejects a decision that lacks `ra_query_callers`
citations for the changed signature — layering on the existing
`required_anchor_kinds` / `CitationFailure` machinery (`recon_gate.md`), which
today checks citation *presence and span-resolution* but never citation *kind*.

**Doctrine reconciliation (the load-bearing v2 correction).** The ra-query
bounded context is currently spec'd **degrade-open, `retire-when: never`** in
three places: `INV-ra_query-degrade-open` (`ra_query.md:152`),
`RaQueryOutcome::BinaryMissing` → skip-the-gate (`ra_query.md:89-107`), and the
precommit gate's `SkippedNoRaQuery` (`precommit_callers_gate.md:148-152`). That
doctrine was correct when ra-query was a *best-effort local binary that might be
absent*. **The sidecar makes ra-query guaranteed per brief** — so "absent → skip"
no longer describes reality: an absent index is now an *infra failure* (D1), not
a tolerated skip. The transcription (§6) therefore **amends** `ra_query.md`,
`precommit_callers_gate.md`, and `brief_retry_budget.md` to scope degrade-open to
the legacy optional-binary path and route sidecar-unavailability to `InfraBlocker`
— it does NOT lay a new contradicting spec alongside them (graph-specs would read
that as split-brain).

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
carries the same forward-only framing; align it.)

Two confrontation findings constrain this slice:

- **The "refactor-class" predicate does not exist yet and must be invented.**
  `TaskShape` (`brief_classification.md:9`) has `Mechanical`, `Feature`,
  `BugFix`, `Portage`, … but **no variant meaning "changes a signature/type"**
  (`Mechanical` also covers pure renames with no cascade; `ValidatorPipeline::
  Refactor` derives from `Portage`/`Sweep`, not signature-change). The mandate's
  gate condition (Slice D2 + this prompt) needs either a new `TaskShape` row with
  a `required_anchor_kinds()` entry, or verb-level detection of a
  signature/type-changing verb in the recon pass. This is the one genuinely-new
  predicate the design rests on; transcribe it into `brief_classification.md`.
- **Adjacent prior art — do not split-brain.** A reverse-caller mechanism
  already exists, but in the *inverse* direction: `ra_query_callers_count_at` /
  `run_pre_commit_callers_gate` (`coder_claude_runner.rs:901,923`) counts callers
  of *newly-added* pub items (zero callers ⟹ orphan/dead-pub blocker). Slice E
  needs callers of a *changed/removed* signature, at recon time, before
  scaffolding — distinct, but the two MUST share the `ra_query_callers` surface
  and not grow a second caller-counting path.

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

1. **This RFC** ratified (dry-run confrontation done — this v2; operator
   ratification pending).
2. **Slice A** (ra-query#40) lands first — it gates B–F; nothing agentry-side
   works without a network-served ra-query. Dispatched on `yg/ra-query` (its
   own topology), not the agentry self-host fleet.
3. Captain **transcribes** (precursor agentry-self PR — Captain-direct, the
   spec/doctrine layer is not delegable to the fleet):
   - the `McpServer` remote-variant prose into `specs/concepts/registry.md ##
     McpServer`, with the new `pub` shape pre-staged in `specs/drafts/` (none
     exists yet) so Slice B promotes it with the type;
   - the **degrade-open amendments** to `ra_query.md`, `precommit_callers_gate.md`,
     and `brief_retry_budget.md` (Slice D doctrine reconciliation) — scoping the
     `retire-when: never` invariants to the legacy optional-binary path and
     routing sidecar-unavailability to `InfraBlocker`;
   - the **refactor-class predicate** into `brief_classification.md` (Slice E) —
     the one genuinely-new concept; subject its own `## Spec-first discipline`
     CREATE-justification (does an existing `TaskShape` variant cover it? the
     confrontation says no).
4. **Slices B–F** dispatched as agentry-self code briefs against the
   pre-existing spec. B (type + materializer + spec promote) → C (auxiliary spawn
   seam + readiness node + URL injection) → D (readiness probe + InfraBlocker /
   recon-gate kind-check) → E (recon-prompt mandate + predicate wiring) → F
   (seed). C depends on B; C+D depend on A's readiness signal; E depends on the
   predicate from step 3; F is a leaf. **Slice B carries the
   validate-against-real-claude step** for the remote-entry schema (the
   unverified external assumption) before C relies on it.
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

The confrontation pass closed the spawn-seam, teardown, and readiness-ordering
questions (now decided in §4 Slice C). These remain:

- **The unverified claude remote-entry schema (highest risk).** That the claude
  CLI's `mcpServers` accepts `{"type": "sse"|"http", "url": ...}` is asserted by
  this RFC, pinned by no in-repo test, and **fails silently** if wrong (the same
  0-tool class as `status=pending`). Slice B MUST validate the exact remote-entry
  shape against a real claude client before Slice C depends on it. This is
  mechanism, but its failure mode is the very silence this RFC exists to kill.
- **Transport choice** (SSE vs streamable-HTTP): defer to ra-query#40 + what the
  claude client supports cleanly. Mechanism, not contested design.
- **`McpServer` shape** (tagged enum vs `url`-xor-`command` optional): both
  thread `deny_unknown_fields` + stdio-JSON backward-compat (§4 Slice B);
  `specs/dialect.md` resolves it. Mechanism.
- **Refactor-class predicate placement:** a new `TaskShape` variant +
  `required_anchor_kinds` row vs verb-level signature-change detection in the
  recon pass (§4 Slice E). The genuinely-new concept; its CREATE-justification
  runs in the transcription PR (§6 step 3).
- **Cost / scope-to-refactor:** one extra Rust-image container per brief (index
  build time + memory). Evaluate whether non-refactor briefs (no signature/type
  change — Slice E's predicate) skip the sidecar entirely to save the cost, or
  whether the index is cheap enough to always run.

**Was a TeamCreate council needed?** No — the contested fork (sidecar vs
host-daemon) was operator-decided; the remainder is mechanism + spec-resolvable
shape, and councils are not for implementation detail (the patience scar). The
read-only confrontation pass is the right hardening tool here; a council is
warranted only if operator ratification surfaces a genuine design fork this draft
missed.
