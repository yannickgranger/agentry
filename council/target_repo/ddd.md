# ddd-specialist lens verdict — target_repo

## §1 — Archaeology (DDD view)

### Bounded context map: what owns what today

The core finding is a **concept without a context**. Every bounded context in
agentry references `target_repo` as a consumer; none OWNS it. The spec
directory has no `specs/concepts/target_repo.md`. The consequence: each
context has silently invented its own definition of the same concept, and
those definitions have drifted.

Contexts that use `target_repo` and what they assume it contains:

| Context | File:line | Assumed shape | Used as |
|---|---|---|---|
| Intake validation | `crates/orchestrator-runtime/src/intake_validation.rs:53-55` | bare `owner/repo` string | cfdb keyspace key |
| Intake validation | `crates/orchestrator-runtime/src/intake_validation.rs:63` | bare `String` field on `EnsureExtractedRequest` | clone URL derivation input |
| Anchor resolver | `crates/orchestrator-runtime/src/anchor_resolver.rs:31-41` | bare `owner/repo` string | slug source for cfdb + filesystem paths |
| Profile fetching | `crates/orchestrator-runtime/src/redis_io.rs:382-404` | bare `owner/repo` split on `/` | forge API path segments |
| Profile fetching | `crates/orchestrator-runtime/src/redis_io.rs:457-467` | validated `owner/repo` | `MalformedTargetRepo` error variant |
| Configuration | `specs/concepts/configuration.md:40` | bare slug | combined with `default_host` to build clone URL |
| Registry/Project | `crates/orchestrator-types/src/project.rs:46-47` | `agency:yg/qbot-core` forge-prefixed shorthand | forge list for a project |
| Registry/Project | `crates/orchestrator-types/src/project.rs:54-59` | full HTTPS URL | workspace allocation anchor |
| Captain CLI | `crates/orchestrator-runtime/src/bin/captain.rs:40` | bare `owner/repo` | brief payload field |
| Brief payload | `crates/orchestrator-types/src/brief.rs:75` (opaque `Payload`) | untyped JSON field | routing key |
| Brief contract | `specs/concepts/brief_contract.md:68` | implicit | file-path base for `precursor_artifacts` |
| Preflight criterion | `specs/concepts/preflight_criterion.md:27` | bare string read from JSON | workspace cd target |
| Profile concept | `specs/concepts/profile.md:6,9,13,64,86` | bare string | forge API path, slug, key |
| Registry spec | `specs/concepts/registry.md:166` | bare string | transitional fallback for briefs without a `Project` |

**No context owns the invariants**. The validation at `redis_io.rs:457-467`
(owner/repo structure) lives in the Profile fetch adapter. The slug
sanitization at `anchor_resolver.rs:50-61` lives in the Anchor resolver.
The `_unknown` fallback at `intake_validation.rs:55` lives in Intake
validation. Three contexts hold partial authority over the same invariants
— a textbook split-brain failure.

### Homonym report

Three names, three shapes, one concept:

1. **`target_repo`** (Shape A) — `"yg/agentry"`. Forge is implicit; resolved
   via `configuration::ForgeConfig.default_host`. Dominant in runtime code:
   `intake_validation.rs`, `anchor_resolver.rs`, `redis_io.rs`, `captain.rs`.

2. **`repo_url`** (Shape B) — `"https://forge.example/owner/repo.git"`. Full
   clone URL. Lives on `Project` (`project.rs:59`). Forge is explicit. Used
   only when a `Project` carries a workspace allocation.

3. **`forges[]`** (Shape C) — `["agency:yg/qbot-core", "github:yg/other-repo"]`.
   Forge-prefixed shorthand list. Lives on `Project` (`project.rs:46-47`).
   Encodes the mapping from forge identity to owner/repo for all repos a
   project touches.

These are NOT three shapes of the same value object. They encode different
information:
- Shape A answers: "which owner/repo on the configured default forge?"
- Shape B answers: "which clone URL is the workspace backed by?"
- Shape C answers: "what is this project's multi-forge presence?"

However, the DDD question is: **are they the same CONCEPT?** Yes — all three
are answering "where does the work happen for this brief?" They are the same
concept with three notations. Two of the three notations (A and C) are
complementary; Shape B (full URL) is a derivation of Shape C rather than a
peer concept.

### Ubiquitous language analysis

Operators (captains, role authors) consistently use the phrase `target_repo`
with the shorthand `owner/repo` notation. Evidence:

- `captain.rs:40` — CLI arg help text: *"Forge shorthand for the target repo,
  e.g. `yg/agentry`."*
- `docs/dogfood-protocol.md` (referenced in CLAUDE.md) — uses `target_repo`
  throughout the brief skeleton
- `specs/concepts/profile.md:6` — *"A per-project configuration manifest read
  from `.agentry/profile.toml` in each target_repo"* — operators say
  "target_repo" as a noun referring to the repository they work on
- `specs/concepts/preflight_criterion.md:27` — *"reads `brief.payload.target_repo`"*
  — the runtime spec uses the term as the slot name

The term `target_repo` is the ubiquitous language. Operators say it. Role
authors read it from payload. Captain CLI emits it. The alternatives
(`repo_url`, `routing_target`, `workspace_repo`) are implementation-site
vocabulary, not domain vocabulary.

**However**, `target_repo` currently conflates two sub-concepts:
1. **The routing key** — which repository a brief acts on (forge + owner/repo)
2. **The workspace URL** — the clone URL used to allocate a workspace

These are related but not identical. The routing key is what the captain
specifies; the workspace URL is derived from the routing key + forge config.
The current conflation is the root cause of Shape B (`repo_url`) existing
as a separate field on `Project` — it tries to short-circuit the derivation
by storing the URL directly.

### Identity shape analysis

Is `target_repo` a value object or an entity?

**Value object.** The decisive test: two briefs with the same `target_repo`
value are routing to the same repository; there is no additional identity
beyond the content. `"yg/agentry"` means the same thing regardless of when
or where it appears. It has no lifecycle — it does not transition through
states. It is not persisted independently of the brief that carries it.

The slug derivation (`sanitize_target_repo_slug`) further confirms value
object nature: the slug is deterministically derived from the value, with no
identity beyond the bytes.

`TargetRepo` is a value object. Its aggregate root is `Brief` (as a routing
field on the brief) or `Project` (as a primary repo declaration). The value
object has no independent aggregate.

### Context relationship assessment

The correct context map for `target_repo`:

- **Briefing context** (owns `Brief`) — **the owning context for the routing
  key concept**. A brief without a routing key is incomplete; the routing key
  invariants (valid owner/repo structure, no empty segments) are part of
  Brief's validity. The Briefing context's invariants ARE violated when
  `target_repo` definition changes.
- **Intake validation context** — **Conformist** to Briefing. It reads the
  routing key from the brief without translation; its validators enforce
  structural wellformedness that should be enforced earlier (at brief
  construction), not here.
- **Profile context** — **Conformist** to Briefing. It uses the routing key
  to derive a forge API URL. The derivation (owner/repo → API URL) is an
  infrastructure concern local to the Profile adapter, not a domain concept.
- **Registry/Project context** — **ACL candidate**. `Project.forges[]` encodes
  a richer concept (multi-forge presence) that includes the routing key as
  a component. The `repo_url` on `Project` is a derived field that belongs
  in the ACL translation layer, not in the core `Project` record.
- **Anchor resolver context** — **Conformist** to Briefing. The slug
  derivation is a pure local transformation from the routing key.
- **Configuration context** — **Conformist** to Briefing. Combines routing key
  with `default_host` to produce a clone URL; this derivation is local.

**Published Language pattern is appropriate for `TargetRepo`.** The Briefing
context should expose a typed `TargetRepo` value object as its Published
Language. Every other context is a consumer; none should redefine the concept.

### The `Project` relationship

`Project.forges[]` (Shape C) is a DIFFERENT concept from `target_repo`. It
answers "what is this project's presence across forges" — a multi-valued,
multi-forge mapping. The single-brief routing key (`target_repo`) is ONE
entry from that list for a given brief execution.

The transitional path described in `registry.md:166` — briefs without a
project fall back to `brief.payload.target_repo` — confirms the intended
direction: `Project` is the durable record; `target_repo` in the payload is
the transitional path. Eventually every brief carries a `Project`, and the
routing key is resolved from `Project.forges[]` rather than from the
payload.

This architectural intent means **the canonical type must be defined at the
Briefing context level**, not the Project/Registry level. The Project will
CONSUME `TargetRepo` as a value type in its `forges[]`, not define it.

## §2 — Proposed spec contribution

### Decision 1 — Canonical shape: Option C (both, with typed newtype)

**`TargetRepo` is the routing key**. `Project` is the policy envelope. A
brief carries either a `project: ProjectSlug` (resolved server-side to a
`Project`) OR a bare `target_repo: TargetRepo` in its payload (transitional
path). This matches the current `registry.md:166` transitional clause
exactly.

The typed newtype `pub struct TargetRepo(String)` replaces the bare String.
It carries a canonical forge-qualified shorthand form internally.

### Decision 2 — Identity shape: forge-qualified shorthand

**Canonical form: `forge:owner/repo`** (Shape C vocabulary, applied to
single-value routing key).

Rationale:
- Shape A (`owner/repo`) loses forge identity. When a brief routes to
  `"yg/agentry"` it is ambiguous: is this on agency.lab, github.com, or
  somewhere else? Today the ambiguity is resolved by `ForgeConfig.default_host`
  at derivation time — meaning the routing key is not self-contained. A
  self-contained routing key is an invariant requirement for security
  (credential scoping) and for multi-tenant contexts (external projects).
- Shape B (full HTTPS URL) is a derivation, not a routing key. It encodes
  transport detail (`https://`, `.git` suffix) that the routing key should
  not care about. URL construction belongs in the infrastructure adapter.
- Shape C vocabulary (`forge:owner/repo`) is already used in `Project.forges[]`
  and is self-contained: forge identity is explicit, owner/repo is explicit,
  no transport detail leaks in.

The canonical `TargetRepo` value holds `forge:owner/repo` internally. Methods
on the type:
- `TargetRepo::parse(s: &str) -> Result<Self, TargetRepoParseError>` —
  accepts both `owner/repo` (defaulting to the implicit forge) and
  `forge:owner/repo`. The implicit-forge path is the transitional
  compatibility shim; it will be banned after the migration completes.
- `TargetRepo::forge(&self) -> &str` — the forge id
- `TargetRepo::owner(&self) -> &str`
- `TargetRepo::repo(&self) -> &str`
- `TargetRepo::slug(&self) -> String` — the filesystem/keyspace-safe slug
  (replacing `sanitize_target_repo_slug`)
- `impl Display for TargetRepo` — emits `forge:owner/repo`
- `impl FromStr for TargetRepo` — parses `forge:owner/repo`

### Decision 3 — Location: `orchestrator-types/src/target_repo.rs`

New module in `orchestrator-types`. Clean separation from `project.rs` —
`Project` will consume `TargetRepo` as a type, not define it. The owning
context is Briefing, not Registry; locating the type in `project.rs` would
express the wrong ownership.

### Decision 4 — Migration: parallel typed accessor

Introduce `Brief::target_repo() -> Option<TargetRepo>` that parses
`self.payload.get("target_repo")`. Ban new `payload.get("target_repo")`
call sites via cfdb (except the accessor itself). Existing call sites
migrate via sweep brief. The JSON wire shape of `brief.payload.target_repo`
stays as `"owner/repo"` or `"forge:owner/repo"` string — no break-glass.

### Decision 5 — cfdb invariants

See §3 non-negotiables. The DDD-lens contribution:

- **Routing key must be self-contained**: every new `TargetRepo` constructed
  without an explicit forge id must pass through the explicit-forge accessor
  (not raw string construction).
- **No duplicate routing key resolution**: one canonical resolver
  (`TargetRepo::forge()`) — no parallel implementations in adapter modules.

### Decision 6 — Naming: `target_repo` / `TargetRepo`

**`target_repo` is the canonical name**. The DDD lens confirms this:
it is the ubiquitous language as spoken by operators, captains, and role
authors. The alternatives are worse:
- `routing_target` — technical vocabulary, not domain vocabulary
- `repo` — too short, collides with `Project.forges[]` entries
- `workspace_repo` — conflates the routing key with workspace allocation

The type name is `TargetRepo` (PascalCase of `target_repo`). The field name
on `Brief` (once typed) and in `EnsureExtractedRequest` stays `target_repo`.

### Proposed spec fragment (markdown)

```markdown
<!-- aliases: repo_url, routing_target, workspace_repo, clone_url (as routing concept) -->

# TargetRepo

> Status: **draft**.

The routing key that names the repository a brief acts on. A `TargetRepo`
is a value object — identity is entirely in its content. It is the
Published Language of the Briefing context, consumed by every other
context that needs to locate a repository.

The canonical form is `forge:owner/repo` where `forge` is the forge
identifier declared in `configuration::ForgeConfig`, `owner` is the
repository owner, and `repo` is the repository name. The bare `owner/repo`
form (no forge prefix) is the transitional path and will be banned after
migration completes.

## TargetRepo

The routing key value object. Wraps a forge-qualified shorthand string.
Carries parsing, validation, and slug-derivation logic so each consuming
context does not reimplement the same split-on-`:` and split-on-`/`
operations.

- depends on: TargetRepoParseError

## TargetRepoParseError

Typed parse error for `TargetRepo::parse`. Variants: `MissingOwner`,
`MissingRepo`, `AmbiguousForge` (bare `owner/repo` used where a forge-
qualified form is required).

#### Operational invariants (not enforced by graph-specs)

- Every `TargetRepo` carries a non-empty forge id, owner, and repo name.
  The forge id must be registered in `ForgeConfig`; validation at brief
  intake is gated by F1b.
- No `TargetRepo` value may be constructed by splitting a raw string
  outside of `TargetRepo::parse` / `TargetRepo::from_str`. Enforced by
  cfdb ban rule: any call site that splits on `"/"` inside a string
  known to hold `target_repo` content and lives outside
  `orchestrator-types::target_repo` is a violation.
- `TargetRepo::slug()` is the sole canonical derivation of the
  filesystem- and keyspace-safe slug. `sanitize_target_repo_slug` is
  deprecated; its call sites migrate to `TargetRepo::slug()` in the
  sweep brief.
- `Brief::target_repo() -> Option<TargetRepo>` is the sole accessor for
  the routing key on a brief. Direct `payload.get("target_repo")` calls
  outside `orchestrator-types::brief` are banned by cfdb rule.
- `Project.forges` entries are `TargetRepo` values (after migration).
  A project with `forges: []` is valid (project-level budgeting without
  a repo binding), but cannot resolve a workspace for any brief.
- `repo_url` on `Project` is a derived field — computed from the
  primary `TargetRepo` in `forges[]` at workspace allocation time, not
  stored independently. After migration, `Project.repo_url` is removed;
  the derivation moves to the workspace allocator adapter.

## Context Mapping

`TargetRepo` is Published Language of the Briefing context.

- **Briefing → Intake validation**: Conformist. Intake validation reads
  `Brief::target_repo()` without translation. The structural validation
  (`owner non-empty`, `repo non-empty`, `no nested slash`) is enforced
  by `TargetRepo::parse` at brief construction, not by the intake adapter.
- **Briefing → Profile**: Conformist. The profile fetcher calls
  `target_repo.owner()` and `target_repo.repo()` to construct the forge
  API URL. No translation layer needed — the Profile adapter reads the
  Published Language directly.
- **Briefing → Anchor resolver**: Conformist. The anchor resolver calls
  `target_repo.slug()` to derive the cfdb keyspace name. One call, no
  re-parsing.
- **Briefing → Registry/Project**: ACL (light). `Project.forges[]` entries
  will be typed as `Vec<TargetRepo>` after migration. Until then, the
  Registry context holds a transitional string-form that the adapter
  parses into `TargetRepo` at resolution time. No permanent ACL is needed
  because the same value type is used on both sides; the adapter-local
  parse is the ACL.
- **Briefing → Configuration**: Conformist. `ForgeConfig.default_host` is
  used by `TargetRepo::parse` for the transitional implicit-forge case only.
  After migration the routing key is always forge-qualified; `default_host`
  becomes irrelevant to routing key construction.
```

## §3 — Non-negotiables

1. `target_repo` is the canonical concept name. `TargetRepo` is the canonical
   type name. No alternative (`routing_target`, `repo`, `workspace_repo`) may
   appear in `specs/concepts/target_repo.md` as a primary term. Aliases belong
   in the `<!-- aliases: ... -->` HTML comment only. **CONTESTED** — anti-drift/
   naming lens may prefer a shorter name; I hold `target_repo` because it is
   the documented ubiquitous language in captain CLI help text
   (`captain.rs:39`) and every existing spec that references the concept.

2. `TargetRepo` is a **value object**, not an entity. It has no surrogate key,
   no lifecycle, no independent persistence. Any proposal to give it an id or
   persist it independently is out of scope for this council. Not contested.

3. The canonical internal form is **forge-qualified** (`forge:owner/repo`). The
   bare `owner/repo` form is a transitional parse input, not the canonical wire
   form for new call sites. **CONTESTED** — the agentry-expert lens will likely
   resist changing the existing JSON wire format; my position is that the JSON
   field value in `brief.payload.target_repo` can keep accepting bare
   `owner/repo` strings (backward compatibility) but `TargetRepo::display()`
   always emits forge-qualified form so new code is self-contained.

4. **Briefing context owns `TargetRepo`**. The type lives in
   `orchestrator-types/src/target_repo.rs`. It does NOT live in
   `project.rs` — Project is a consumer of TargetRepo, not its owner.
   Not contested (aligns with clean-arch priority for `orchestrator-types`).

5. `sanitize_target_repo_slug` is deprecated in the same PR that introduces
   `TargetRepo`. Its logic moves into `TargetRepo::slug()`. No caller outside
   `orchestrator-types::target_repo` may call the function after the migration
   sweep. Not contested.

6. `Project.repo_url: Option<String>` is a **derived field** that should be
   removed after migration. It is not a peer concept to `TargetRepo`; it is
   a workspace-allocation shortcut that predates the typed routing key. Its
   removal is a deliverable of the follow-on topology council (out of scope
   here) but the spec MUST declare it as deprecated. **CONTESTED** — registry
   or project-council lenses may object to deprecating `repo_url` in this
   council's scope.

7. The **ACL between Briefing and Registry** is thin (one `TargetRepo::parse`
   call in the adapter). No permanent ACL layer is warranted. A full
   Anti-Corruption Layer would be overengineering for a value object that is
   the same concept on both sides of the boundary. Not contested.

8. `Brief::target_repo() -> Option<TargetRepo>` must be the **sole accessor**
   on `Brief` for the routing key. Direct `brief.payload.get("target_repo")`
   outside `orchestrator-types::brief` is a cfdb ban-rule violation after
   the typed accessor lands. This is the migration fence that makes the sweep
   enforceable. **CONTESTED** — agentry-expert lens may want the ban rule to
   be softer (warn rather than error) during the sweep window; DDD says the
   fence must be structural to prevent re-introduction.

**CONTESTED count: 4** (items 1, 3, 6, 8).
