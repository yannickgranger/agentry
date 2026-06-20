# Registry

The bounded context that owns the *catalog of what teams and agents exist*.
Roles, teams, and projects are records: typed, versioned, editable through
the dashboard, and read at dispatch time by `execution`. Registry owns the
shape of those records and their invariants; it does not own how they are
persisted (that is the persistence adapter) or how they are used at runtime
(that is `execution`).

## RoleName

Identifier for a role. Lowercase + hyphens, unique within the registry.

## RoleRef

A version-pinned reference to a role: `(name, version)`. Team topologies
hold `RoleRef` values rather than bare names so a topology committed today
keeps resolving to the exact role specs it was authored against — even as
new role versions are registered.

## McpServer

Owns the MCP server launch-contract declaration on a role. Each entry
describes one MCP server the claude process connects to — either a local
**stdio subprocess** (`command` set) or a **remote HTTP server** (`url` set;
the per-brief sidecar deployment). The two forms are mutually exclusive.
Fields:

- `name`: symbolic server id, e.g. `ra-query`. Passed to claude as the
  server label.
- `command`: container-side absolute path to the executable to invoke,
  e.g. `/usr/local/bin/ra-query`. Required for the **stdio** form; absent for
  the remote form.
- `args`: argument vector handed to the subprocess after `command`. Defaults
  to empty. Stdio form only.
- `env`: per-server environment variables passed to the subprocess only —
  not visible to the role's own claude process. `BTreeMap` ensures
  deterministic JSON serialization so identical role definitions produce
  byte-identical on-disk MCP config files across spawns. Stdio form only.
- `url`: when set, the entry is a **remote** MCP server reached over the
  network (e.g. `http://<sidecar>:PORT/mcp`); `command`/`args`/`env` are then
  absent. Optional; mutually exclusive with `command` (the "`url` xor
  `command`" rule, enforced by a post-deserialize validator since serde cannot
  express it). The seed may carry a placeholder the spawner resolves per-brief
  (see `spawner.md #### RaQuerySidecar`). Backward-compatible: existing stdio
  entries omit `url` and deserialize unchanged.
- `always_load`: optional; when `true`, renders the claude `alwaysLoad` flag so
  the server's tools register at session start rather than deferring behind
  tool-search. Used by the remote `ra-query` entry so `ra_query_*` tools are
  reliably offered during the recon pass.

Materialization at spawn time is owned by the spawner: when a role declares
non-empty `mcp_servers`, the spawner calls `materialize_mcp_config` to render
the list into a `{"mcpServers": {...}}` JSON document, writes it to a
per-spawn host temp file, and bind-mounts it read-only into the container.
For a **stdio** entry the rendered object is `{"command","args","env"}`; for a
**remote** entry it is `{"type":"http","url"[,"alwaysLoad"]}` (the claude MCP
client's `type` field discriminates the two: `stdio` vs `http`; `sse` is
deprecated). Empty `mcp_servers` produces no mount — the spawn behavior is
byte-identical to the pre-A1b path. Introduced in Slice A1b of #1241; the
remote form added for the ra-query sidecar (RFC
`docs/rfc/RFC-ra-query-sidecar-semantic-index.md`, #1697).

#### Distinct from

- The MCP `type` **transport** (`stdio` | `http`) declared here is distinct
  from the **brief-state-stream transport** (the SSE/Redis connection layer
  owned by `brief_state_stream.md`). Same word, disjoint concepts: this one is
  how a role's claude process reaches an MCP tool server; that one is how brief
  state events are streamed to observers.

## WorkspaceMount

A role's declaration that it wants the brief's workspace bind-mounted into
its container. Names only the container-side path (e.g. `/workspace`) and
a read-only flag; the host path is chosen by the daemon at brief dispatch
from the allocated `BriefWorkspace`. A role without a `WorkspaceMount`
runs with no brief-scoped scratch space (echo / naughty / speaker etc.);
a coder-style role with one can clone, edit, and commit a working tree
that later roles in the same brief also see.

## AgentRole

The full specification of one kind of agent container: name, version, model
hint, system prompt, base image, package manager, inline
entrypoint script, extra binaries to install, MCP servers, baseline tool
allowlist, baseline permit scope, env passthrough list, mounts, optional
workspace mount, a `sccache` flag that wires the container to the
shared sccache-redis compile cache over the `agentry-net` podman network,
and an optional `precondition` (see `## RolePrecondition` below) that
the daemon evaluates against `Brief.payload` at ready-set time to elide
the spawn entirely when the role's degrade-to-shipped path would fire
inside the container anyway. The role also carries `recon_phase`, a
boolean (default `false`) that, when `true`, triggers the coder two-pass
recon lifecycle: the executor runs a `:ro` recon pass before the `:rw`
write pass within one dispatch, while `false`/absent runs the single write
pass unchanged.

The role also carries `extra_bootstrap`: extra shell commands executed as
part of the container's bootstrap sequence, one per entry, appended AFTER
the package-manager install and BEFORE the role's entrypoint script.
Typical use: `rustup component add rustfmt clippy` for rust-based roles.
Empty means no extras. The role may also carry `exitpoint_script`: an
optional bash program the spawner runs AFTER the entrypoint exits 0,
BEFORE the terminal verdict. Used for role-local gates that augment the
entrypoint's work (e.g. a coder running a project-specific lint pass or
a `cargo fmt --check` baseline before emitting `shipped`). `None` means
the entrypoint is solely responsible for the terminal event.

The role also carries `prebaked`, a boolean (default `false`) that declares
the role runs on a **baked image-class** (`provisioning.md ## ImageManifest`,
RFC §5 zero-spawn-install) which already embeds the baseline tools plus the
role's `binaries`. When `true`, the spawner OMITS the spawn-time package
install entirely — the container brings up the baked image and customises with
code only (`extra_bootstrap` still runs, as it is code customisation, not a
package install); `binaries` then documents what the image-class MUST bake. A
prebaked role therefore MUST reference a manifest-declared baked class
(`localhost/agentry-agent` / `localhost/agentry-toolchain`) whose baked
`packages` cover its needs — a binding the
`prebaked_image_baked` fence enforces against the committed manifest. Stock-image
roles (alpine/debian/rust) leave it `false` and install at spawn as before; the
flag is the transitional split the install-path drop removes once every class a
role uses is baked. `#[serde(default)]` — role JSON predating the field
deserializes as `false` (install at spawn).

The role also carries `verified_anchor_kinds`: the list of `AnchorKind`s
(see `brief_contract.md ## AnchorKind`) this role verifies. It is the
role-**data** binding that inverts the verification axis of the former
hand-maintained `role_kind` catalog out of the orchestration core — a role
declares what it verifies; policy reads the declaration without naming any
concrete role. The intake anchor-coverage gate consumes it: a brief whose
`TaskShape::required_anchor_kinds()` names a kind the brief's contract also
carries must dispatch on a topology where at least one role lists that kind
here, else the brief is rejected (`intake_validation.md ## IntakeError`,
`TopologyMissingVerifier`). `#[serde(default, skip_serializing_if =
"Vec::is_empty")]` — existing role JSON deserializes as `[]` (the role
verifies no anchor kind). Retiring or swapping a verifier is therefore a
pure data edit: move `["behavior"]` from one role's JSON to another and
`just reseed`; the core never recompiles.

Roles may pair up as sibling reviewers. The `agentry-self-host-v0` team
has two reviewers as siblings in `message_graph` (both list the coder as
their rework-target upstream via `MessageEdge`): `reviewer-mechanical-agentry`
(cargo fmt/clippy/test — machine truth) and `reviewer-claude-agentry` (LLM
review — naming, design, clarity, invariants). The current scheduler
executes them sequentially (mechanical first, then claude); the DAG
scheduler in issue #13 will enable parallel execution. A Blocker from
either reviewer rewinds to the coder, bounded by `team.max_retries`.

The role also carries `profile_class` (see `## ProfileClass`): how it maps to
its profile section at augmentation — the declared replacement for the
`coder-` / `reviewer-` name-prefix match. Defaults to `Other` (no augmentation)
and is omitted from the wire form when `Other`, so only roles in the coder /
reviewer families declare it.

The role also carries `members` (RFC-declarative-workloads §11.7,
RFC-uniform-workload-members §2): the declared per-brief container members
co-scheduled with this role's agent in its `Batch` workload, **beyond the agent's
own primary container**. Each entry is a declared container — a name, image,
command, declared env (literal or render-resolved), volume mounts by name, ports,
readiness probes, an optional resource request — carried in the declared input
form of `provisioning.md ## ContainerSpec` (which this context CONSUMES;
Provisioning OWNS it). The ra-query container is the first such member: a `Batch`
is "the coder (the primary) plus its ra-query member"; the render seam assembles
the full uniform list as `[primary] ++ members`, and there is no `sidecar`
member-kind — a non-primary member is just a member the daemon does not talk to.
**Distinct from `mcp_servers`**: a remote (`url`-form) `McpServer` points the
agent's process *at* a member's MCP endpoint, whereas `members` declares the
*container that serves it* — name, image, mount, command, probe — which an
`McpServer` cannot host; a role names both. The render seam (RFC §6) substitutes
these declared containers into the per-brief `Batch`, binding brief params; this
field is the declared input it reads. `#[serde(default, alias = "sidecars",
skip_serializing_if = "Vec::is_empty")]` — additive and wire-compatible: the
`sidecars` alias reads role JSON predating the rename, role JSON predating the
field deserializes to `[]`, and roles with no non-primary member omit it from the
wire form.

## ProfileClass

How a role maps to its profile section at profile augmentation
(RFC-declarative-workloads §11.3) — the **declared replacement for the
`coder-` / `reviewer-` name-prefix match**. A rich enum, never a name-prefix
string: `Coder` selects the `profile.coder` section, `Reviewer` selects
`profile.reviewer`, and `Other` is every role outside those two families (no
augmentation). The role declares its class as data rather than the selector
inferring it from the name — the "runner declares, never infers" thesis applied
to profile selection. Defaults to `Other`; omitted from the wire form when
`Other`. The field is `registry.md`-owned (here); the selection *behaviour* it
drives is owned by `profile.md ## ProfileRoleSection`. A value object of the
registry model.

## RolePrecondition

Declarative spawn-time gate carried as an optional field on `AgentRole`.
When `Some(precondition)`, the daemon evaluates the predicate against
`Brief.payload` at ready-set computation time, BEFORE issuing the
spawn. Unsatisfied preconditions cause the daemon to synthesize a
`RoleDone(ReworkNeeded)` event with one `Blocker` finding (category
`precondition_unsatisfied`) attributed to the `precondition-policy`
agent id; the lifecycle projector folds this into `Walking.evidence`
and the FSM treats the synthetic verdict as a real rework signal,
bounded by `team.max_retries` before terminating `Failed`. Issue
#1000 introduced the elision; issue #1193 flipped the verdict from
`Shipped` to `ReworkNeeded` so malformed briefs no longer silently
pass through an empty verification fan-out. Spawn cost (~25 s) is
still saved.

The initial variant is `RequiresBundlePath { ptr }`: satisfied iff the
JSON pointer `ptr` resolves to a non-null, non-empty value in
`Brief.payload` (non-empty array, non-empty string, or any other
non-null scalar / object). The pointer is rooted at `Brief.payload` —
NOT at the `bundle.brief.payload` wrapper the role-runner sees inside
the container — because the daemon evaluates the precondition against
the brief directly, before the spawner constructs the bundle.

Doctrine alignment: the runtime degrade-to-shipped paths inside role
binaries (e.g. `ac_verifier_runner.rs:91-104` for empty
`acceptance_criteria`) remain as the architectural backstop. The
precondition is the dispatch-time elision, NOT a replacement for the
runtime check — the verdict semantics are identical either way; only
the spawn cost differs (~25 s of pure podman start + bundle parse +
teardown saved per affected role). A role with no declared
precondition continues to spawn unconditionally (`None` is the
default, preserving pre-#1000 behaviour).

The barrier semantics extend cleanly: the daemon includes every
precondition-skipped role in the `expect_shipped` argument to
`await_fsm_settled` at end-of-iteration, so the next outer iteration's
`compute_ready` reads `Walking.evidence` that reflects both dispatched
outcomes and synthesised skips.

## PreconditionSkip

Per-role record carrying the unsatisfied JSON pointer alongside the
`RoleRef`, returned by
`crate::precondition::partition_by_precondition` and consumed by
`crate::precondition::synthesize_precondition_skip`. Two fields:
`role_ref` (the role that was elided) and `pointer` (the JSON pointer
the role's `RolePrecondition::RequiresBundlePath` expected to resolve
against `brief.payload`). Issue #1193 introduced the struct so the
downstream synthetic event can attach a Blocker `ReviewFinding` naming
the missing payload path — pre-#1193 the daemon dropped the pointer
on the floor and the synthetic event carried zero diagnostic.

Sibling helper `build_precondition_skip_finding(role_name, pointer)`
constructs the Blocker `ReviewFinding` from a `PreconditionSkip`'s
data. Wire-form pinned by tests in
`crates/orchestrator-runtime/tests/groups/permit_precondition/precondition_partition.rs`:
`severity = Blocker`, `category = "precondition_unsatisfied"`
(matching the `PRECONDITION_UNSATISFIED_CAUSE` const verbatim so
downstream observability filters keep working), `origin = Mechanical
{ tool: "precondition-policy", rule: "requires_bundle_path" }`,
single `requirements` bullet naming the missing payload path so a
rework-driven coder (or operator re-dispatch) has a structured
pointer to act on.

## TemplateContext

Runtime-config-derived values made available to JSON role files at seed
time. The seed context derives `home`, `forge_net_allow` (from
`ForgeConfig.default_host`), `forge_write_permits` (one per
`ForgeConfig.allowed_owners` entry), and an optional `sccache_net_allow`
(from `SccacheConfig.endpoint`), then passes the bundle through to the
role-directory loader. The loader expands `~/`, `${HOME}`,
`${FORGE_NET_ALLOW}`, and `${SCCACHE_NET_ALLOW}` substrings in any string
field eligible for templating, and treats `${FORGE_WRITE_PERMITS}` as a
list-spread token in `permit_scope`: a `permit_scope` element exactly
equal to that token is replaced inline by every entry of
`forge_write_permits`. A sole `${SCCACHE_NET_ALLOW}` element with no
configured sccache endpoint is dropped rather than emitted as the empty
string. JSON role files therefore stay declarative without baking forge
host, allowed owners, or sccache endpoint into source.

## TeamName

Identifier for a team topology. Lowercase + hyphens, unique within the
registry.

INV-registry-topology-seed-source-of-truth: **a topology record is JSON
source-of-truth — `seed/topologies/<name>.json` is APPLIED (overwrite) at
`agentry:team:<name>:v<version>` on every seed/redeploy, exactly as role
records are seeded.** Editing a topology JSON and re-seeding (via
`just redeploy`) takes effect; the seed never silently retains a stale
record. The seed uses the overwriting `redis_io::save_team` (retry-cap
fenced); the interactive `orchestrator team register` CLI keeps the
first-writer-wins `register_team_strict` (## RegisterOutcome in `runner.md`)
so an operator's manual register does not clobber a live catalog body.
Regression context: the prior seed used the NX register and silently
skipped JSON edits (#1583).

## NodeClass

Tag attached to a topology vertex via `TeamTopology.node_classes`, keyed
by `RoleName`. Wire-form is a bare string (a newtype, not a Rust enum)
so new classes are addable by editing topology JSON only. The literal
value `"operator_gated"` is load-bearing in exactly two `team_validator`
branches: it exempts a node from the registered-AgentRole reference
check (`validator.rs:99`) and from the single-terminal accounting
(`validator.rs:326`) — operator-gated nodes are pure topology vertices
that do not spawn containers. INV-registry-operator-gated-literal:
renaming this wire value silently breaks both branches; the string is
the spec↔code contract and changes to it MUST update both sites
together. Read-only published metadata in alpha (#494). NodeClass has
**no runtime reattach consumer today**: #495 closed shipping a
`RunData`-keyed `should_reattach` (`daemon_resume.rs`), NOT the
NodeClass-keyed reattach once forecast here. The only live consumer is
the two validator exemptions above; `NodeConfig.class` is constructed by
`build_walk_config` and otherwise unread. A NodeClass-keyed partition
consumer is the deferred multi-Captain seam tracked by #1354, not #495.

## NodeId

Stable identifier for a node in the lifecycle DAG. Wire-form is a bare
string (a newtype, not a Rust enum) keyed off the role name so
`NodeId("coder-claude-agentry")` resolves directly to the
`coder-claude-agentry` topology vertex. Derives `PartialOrd`/`Ord` so
it can key a `BTreeMap` — the evidence multiset carried by
`BriefState::Walking` is keyed by `NodeId` and traversed in stable
iteration order. Beta-a (#495 part 1) introduces it alongside the
legacy phase enum; beta-b's walker consumes it.

## MessageEdge

A directed routing edge in a team's message graph: from one role to another,
optionally naming a payload key whose contents become `PermitOverrides` on
the downstream role's permit. Optionally carries a per-edge `gate_policy`
override (read-only in alpha #494; beta #495 wires it into per-edge gate
evaluation).

#### DAG execution semantics (message_graph)

The team's `message_graph` defines both message routing AND the execution
DAG. Roles with no inbound edges fire first; roles with multiple inbound
edges fire when ALL their upstreams have shipped (the join). Sibling roles
with identical upstream sets run concurrently via `tokio::join!`. The
daemon's sequential iteration is gone; the downstream sub-DAG re-enters
the pending state on rework and re-fires when upstream ships again.
Concurrent roles share the brief workspace as readers; the DAG must be
authored so that at most one parallel role mutates the workspace at a
time.

#### Rework routing (rework_target)

When a role emits a `ReworkNeeded` verdict, the daemon synthesizes a
findings Message and the FSM full-resets the brief to the **entry node**
(`brief_lifecycle.md ## BriefEvent`, the rework re-spawn). The routing
contract: **the findings Message MUST be addressed to the role that will
re-run and act on them** — in the worker topologies, the coder at the
entry node. `MessageEdge.rework_target` declares that addressee
explicitly on each edge into a rework-capable role; the legacy fallback
("first upstream of the complaining role") predates intermediate nodes
and is **wrong in any topology where a non-acting role (e.g. a
formatter) sits between the worker and its verifiers** — the findings
land in the inbox of a role that ignores them, the rework worker boots
with an empty findings set, and the round is structurally nil (#1746,
the cause of the nil-rework class the no-op-rework park surfaces).
Topology seeds therefore declare `rework_target` on every edge in
worker topologies; a topology-validation fence rejecting a
rework-capable role whose resolved findings addressee is not on the
rewind path is the #1746 code-layer slice.

Relocated from `execution.md` (now `spawner.md`) post-#666: these are
properties of the `message_graph` itself, not of `RoutedMessage` (the
envelope type, owned by `spawner.md`). The transport types travel along
the edges; the firing rules belong to the graph.

## PermitOverrides

The intersection operator applied to a downstream role's freshly-minted
permit. Narrows `tool_allowlist` and `fs:read:*` / `fs:write:*` scope; empty
fields are no-ops. Emitted by an upstream role via a `Message` event and
extracted by the daemon along a `MessageEdge` that declares the carrier key.

## TeamTopology

The full specification of one team: name, version, role list, message graph,
terminal role, retry budget. Fetched by the daemon when a brief names this
team as its topology. `MessageEdge` and `TeamTopology` both carry
`#[serde(deny_unknown_fields)]`, so any unknown key in a serialized topology
is rejected at parse time — vocabulary integrity is enforced structurally,
not by a runtime check.

## TeamValidationViolation

A single violation surfaced by the team-topology validator. Names the
offending `path` (e.g. `roles[2]`, `message_graph[0].from`, `terminal_role`),
a `ViolationKind` classifying it, and a human-readable `detail`. The
validator collects violations across all five runtime checks without short-circuit,
so a single call may return multiple kinds in one batch.

## ViolationKind

Classification of a `TeamValidationViolation`. `Type` covers empty / zero
where a non-empty / non-zero value is required. `Reference` covers a name
that does not resolve in its target set (a role missing from the registry,
an edge endpoint missing from `topology.roles`, a terminal role missing
from `topology.roles`). `Topological` covers absence of any entry role,
unreachability of `terminal_role` from any entry, or roles in `roles[]`
that no edge references. `Acyclic` covers a cycle in `message_graph`.
`MultipleTerminals` covers more than one role with no outbound edges, or
a unique sink that is not the declared `terminal_role`.
`ReworkAddresseeNotEntry` covers an edge whose per-edge resolved rework
addressee — declared `rework_target` if present; else the edge's own
`from` — is not the DAG entry node. Every edge is checked independently
(per `## MessageEdge #### Rework routing (rework_target)`). Entry-node
outbound edges never violate this check because their `from` is the entry
node itself.

## ProjectSlug

Identifier for a project. Lowercase + hyphens, unique.

## StandingOrders

A project's durable policy: narrative context, default budget shape, default
escalation mode, and any other knobs the team's roles may consult at
dispatch time.

## Project

The full project record: slug, name, forges, default_topology, steward_topology,
standing_orders, and optionally repo_url, base_branch, and max_concurrent_briefs.
Briefs may optionally name a project; when they do, the team's
roles receive the project's standing orders as part of their startup bundle.

A project may optionally carry `repo_url` + `base_branch`. When both are
set, briefs dispatched under this project get their workspace allocated as
a git worktree off a shared bare clone of `repo_url`, tracking
`base_branch`. Briefs without a project fall back to reading `target_repo`
+ `base_branch` from `brief.payload` — this is the transitional path until
every brief carries a project.

Beyond `agentry-self-host-v0` (full pipeline), two lighter topologies exist. `agentry-bugfix-v0` drops `reviewer-claude-agentry` for sub-30-LOC bug fixes where mechanical CI is sufficient. `agentry-spec-edit-v0` drops both reviewers for specs/docs-only changes; the merged-PR CI run catches any spec/code mismatch.

The `ac-verifier-claude-agentry` role is an instance of `AgentRole` slotted between the coder and the reviewer pair in `agentry-self-host-v0`. It reads `brief.payload.acceptance_criteria` (a `Vec<String>`) plus the coder's git diff against `base_branch`, asks claude for a strict-JSON per-AC verdict, and emits one `Finding(blocker, category=ac-violation)` per failed AC plus `done rework_needed`. Empty/missing AC list, missing binary, or invalid claude JSON all degrade to `done shipped` — `reviewer-claude-agentry` is the architectural backstop. The team's `message_graph` uses a dual-inbound trick: the existing `coder→reviewer` edges are preserved, and new `coder→ac-verifier` and `ac-verifier→reviewer` edges are appended AFTER them. The daemon's `team.incoming(reviewer).first()` rework lookup therefore rewinds to the coder (the corrective upstream), not to the (non-corrective) ac-verifier.

The `ac-verifier-grok-agentry` and `ac-verifier-mistral-agentry` roles are OpenAI-compatible cheap-model variants of the AC verifier role family, both running the shared `ac-verifier-openai-compat` binary via `ac-verifier-runner --provider openai-compat`. Vendor identity (xAI vs Mistral) is deployment config: each role's `passthru_env` carries `CHEAP_MODEL_URL`, `CHEAP_MODEL_API_KEY`, and `CHEAP_MODEL`; `permit_scope` restricts outbound network to the appropriate vendor domain (`api.x.ai` for grok, `api.mistral.ai` for mistral). The `model` field in the role JSON is informational (dashboard display only) — the runtime authority is `CHEAP_MODEL`. See `## OpenAiCompatProvider` for the full env contract.

A project may also carry `max_concurrent_briefs: Option<u32>`. When set, this caps the number of briefs from this project that the dispatcher will run concurrently; falls back to the global `Config.max_concurrent_briefs` (default 4) when `None`. The cap is enforced at dispatch time via a per-project semaphore; FIFO ordering of the brief stream is preserved. Briefs without a project share a global `_global` pool.

## AcVerifierProvider

Trait implemented by every LLM backend the ac-verifier binary can call. The verifier core parses the JSON the provider returns; tests use `MockProvider` to drive that core logic without spawning a real LLM. The contract, in prose (the coder owns the exact Rust signature):

- **`verify`** — takes a `system` prompt and a `user` prompt; returns the
  provider's raw response string, fallibly (an I/O failure surfaces as the
  error). The raw string is unparsed — JSON interpretation is the verifier
  core's job, not the provider's.

## ClaudeProvider

The `claude -p --output-format text` provider impl. Shells out to the host claude CLI (bind-mounted at /usr/local/bin/claude inside the ac-verifier container) with the concatenated `system\n\n---\n\nuser` prompt as a single positional arg. No timeout in the binary — the role's bash script wraps the whole invocation in `timeout $CLAUDE_P_TIMEOUT`.

## GeminiProvider

The Gemini `generateContent` provider impl. Shells out to `curl` and POSTs to `https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent` with the system + user prompt split into `system_instruction` and `contents`, `responseMimeType=application/json`. Reads `GEMINI_API_KEY` from the process env and passes it to the curl child via env (never as a literal Rust-level argv entry). Model is resolved at construction time from `GEMINI_MODEL` env (forwarded to the container via `passthru_env` in `seed/roles/ac-verifier-gemini-agentry-v1.json`), falling back to the compile-time default `gemini-2.5-flash-lite` when unset. The resolution is logged to stderr by `ac_verifier_gemini::main` for per-invocation observability. The seed role's `model` field is informational (dashboard display) — the runtime authority is `GEMINI_MODEL`. No timeout in the binary — the role's bash script wraps the whole invocation in `timeout $CLAUDE_P_TIMEOUT`.

## OpenAiCompatProvider

The single OpenAI-compatible cheap-model verifier provider. Implements `AcVerifierProvider` by delegating to the shared `openai_compat_chat` helper. Configured entirely from one canonical cheap-model env contract — `CHEAP_MODEL_URL` (endpoint, required), `CHEAP_MODEL_API_KEY` (bearer key), `CHEAP_MODEL` (model id, required; no compiled-in vendor default) — read at construction by `from_env()`, which errors naming `CHEAP_MODEL_URL` when unset. The key is forwarded to the curl child via env + the `Authorization: Bearer` header on stdin, never in argv.

Vendor identity (xAI Grok, Mistral, or any future OpenAI-compatible cheap model) is **deployment configuration, not code**: each `ac-verifier-*` role injects its own `CHEAP_MODEL_*` values via `passthru_env`, and all run the one `ac_verifier_openai_compat` binary. This collapses the former per-vendor `GrokProvider` / `MistralProvider` — and their `XAI_API_URL` / `MISTRAL_API_URL` split-brain — into one type: two providers were one concept written twice.

Distinct from `GeminiProvider` and `ClaudeProvider`, which speak non-OpenAI APIs and keep their own provider impls.

*The `Input`, `Outcome`, and `Finding` H2s — the ac-verifier verdict
model — moved to `ac_verifier.md ## Input` / `## Outcome` /
`## Finding`. The verdict model is owned by the AC verification
bounded context, not the role-catalog context. See that spec for the
full degrade-open contract and the `ReviewFinding` distinct-from
callout. The four provider H2s above (`ClaudeProvider`,
`GeminiProvider`, `OpenAiCompatProvider`) and the `AcVerifierProvider`
trait stay in `registry.md` — they are the role-catalog's
published-language port into the AC verification context.*

The planner role picks each child's topology from the task signature: `agentry-spec-edit-v0` for specs/docs-only edits, `agentry-bugfix-v0` for sub-30-LOC Rust bug fixes, `agentry-self-host-v0` (default) for everything else. The meta-brief's `payload.child_topology` provides the fallback if the planner omits a child's topology.

The `auditor-claude-agentry` role and `agentry-self-audit-v0` topology emit cargo clippy/build/test/udeps/ra-query reports as trace-stream events. The role bind-mounts host-built ra-query at /usr/local/bin/ra-query (operator runs `just ra-query-binary` to provide it). Two ra-query stages run in addition to udeps: `unwraps --severity critical` (auto-dispatches fix-child briefs for top-K=3 files by critical_count) and `complexity --threshold 15` (report-only). Reports persist in `agentry:brief:<id>:trace`.

Phase 2 — auditor runs `cargo +nightly udeps --output json`, emits one child brief per unused normal/dev/build dep targeting `agentry-bugfix-v0`. Dispatch via `emit_message "_chain_trigger" {next_brief_refs}`.

Roles using `BASH_PRELUDE` export `GIT_SSL_NO_VERIFY=true` and `CARGO_NET_GIT_FETCH_WITH_CLI=true` so cargo can fetch private git deps from internal forges (agency.lab, git.lab) whose certs aren't in the container CA bundle. This matches the pattern projects' own CI workflows already use.

Roles using `BASH_PRELUDE` derive their `claude -p` timeout from the `CLAUDE_P_TIMEOUT` env (default 1200s). Spawner can override per-role for tighter budgets (e.g. reviewer-claude: 300s; archaeologist: 600s) without touching role scripts.

The `ac-verifier-gemini-agentry` role is a Gemini-provider variant of the AC-verifier role family, sibling to `ac-verifier-claude-agentry`. It mirrors the claude variant's shape (read brief's `acceptance_criteria` + coder's diff, ask the model for a strict-JSON per-AC verdict, emit one blocker `Finding` per failed AC, degrade to `done shipped` on missing binary / missing key / parse error). Its bind-mount is `~/.local/bin/ac-verifier-gemini` only — Gemini doesn't need the host claude CLI or credentials. `passthru_env` carries `GEMINI_API_KEY`; `permit_scope` allows `generativelanguage.googleapis.com`. The role is registered in the seed but is NOT yet wired into any team — brief 5 introduces parallel-pipeline mode that fans `agentry-self-host-v0` out to all three providers.

Commandant-authored workflows now cohabit with engine-seeded topologies in the same Redis catalog. `seed.rs` writes its hardcoded `TeamTopology` literals via the overwriting `save_team`; the `orchestrator team register` CLI writes Commandant-authored topologies via the atomic `register_team_strict` (first-writer-wins). Both target the same `agentry:team:<name>:v<version>` key namespace, so the daemon's `fetch_team` is agnostic about which path produced the entry. See `runner.md` for the full operator-facing surface.
_poc_v4: 2026-04-27_

#### Operational invariants

- INV-registry-role-version-pinning: **`TeamTopology` holds `RoleRef` values, NOT bare names.** Per ## RoleRef: a topology committed today keeps resolving to the exact role specs it was authored against — even as new role versions are registered. Bare-name resolution at dispatch time would let a new role version silently re-skin a working topology; the version-pinned ref is the structural fence.
  [enforced-by: prose-only — `pub struct RoleRef { name: RoleName, version: u32 }` in `crates/orchestrator-types/src/team.rs`; `TeamTopology.roles: Vec<RoleRef>`; behavioural coverage in topology-resolution tests with multiple registered versions; retire-when: never — version pinning is a structural-design boundary]

- INV-registry-template-context-derived-at-seed: **`TemplateContext` values are derived at seed time from runtime config; JSON role files expand against them.** Per ## TemplateContext: the seed context derives `home`, `forge_net_allow` (from `ForgeConfig.default_host`), `forge_write_permits` (per `ForgeConfig.allowed_owners` entry), and an optional `sccache_net_allow`, then passes the bundle through to the role-directory loader. The loader expands `~/`, `${HOME}`, `${FORGE_NET_ALLOW}`, and `${SCCACHE_NET_ALLOW}` substrings. Direct env reads in JSON role files would bypass the derived context and break the AGENTRY_-env locality invariant (see configuration.md INV-configuration-env-read-locality).
  [enforced-by: prose-only — derivation in seed.rs `template_context_for_runtime_config`; expansion in the role-directory loader; behavioural coverage in seed-and-load integration tests; retire-when: arch-ban-direct-env-template-in-role-json — when a cypher rule can detect direct env-var references in JSON role files outside the documented `${...}` token set, promote]
