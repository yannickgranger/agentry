# Council target — `target_repo`

> Scope: author `specs/concepts/target_repo.md` + the cfdb invariants that gate it.
> Out-of-scope: Captain role-runner code, Gateway crate, credential resolver
> implementation, external-project topology authoring. Those are separate councils.

## §1 — Scar description

`target_repo` names the repository a brief acts on. It functions as the
routing key, cfdb keyspace key, credential-scope key, workspace-mount target,
and forge-URL source — but it is **not declared as a domain type**. It is a
bare `String` field accessed by `serde_json::Value::get("target_repo")` from
`brief.payload`, with parsing/sanitization scattered across at least four
modules and **three competing shapes** in the codebase.

Until target_repo is canonicalized, three downstream concerns are blocked:

1. **Captain role-runner** (next council) — would bake in a private definition.
2. **External-project topologies** — each would invent its own routing/slug logic.
3. **Gateway** — must thread target_repo from chat intent to brief; needs a
   typed surface to validate against.

The council exists because `target_repo` is **already pervasive** — this is
not greenfield. The deliverable is canonicalization-with-migration-discipline,
not invention.

## §2 — Code archaeology (file:line evidence)

### Three competing shapes for the same concept

**Shape A — `brief.payload.target_repo: String`** (transitional, dominant)

- `crates/orchestrator-runtime/src/intake_validation.rs:53` — `brief.payload.get("target_repo").and_then(|v| v.as_str()).unwrap_or("_unknown")`
- `crates/orchestrator-runtime/src/redis_io.rs:382-404` — `parse_target_repo(target_repo: &str) -> Result<(&str, &str), ProfileFetchError>` splits on `/`
- `crates/orchestrator-runtime/src/redis_io.rs:457-467` — validation: `MalformedTargetRepo` if `owner.is_empty() || repo.is_empty() || repo.contains('/')`
- `crates/orchestrator-runtime/src/anchor_resolver.rs:31-42` — `ResolverContext::for_target_repo(target_repo: &str, workspace_root: &Path)`
- `crates/orchestrator-runtime/src/anchor_resolver.rs:50-61` — `sanitize_target_repo_slug(target_repo: &str) -> String` (canonical slug derivation)
- `crates/orchestrator-runtime/src/intake_validation.rs:64` — `EnsureExtractedRequest { pub target_repo: String, ... }`
- `crates/orchestrator-runtime/src/bin/captain.rs:40` — CLI arg `target_repo: String`
- `crates/orchestrator-runtime/src/bin/captain.rs:218` — passed via brief payload as JSON string
- `crates/agentry-role-runtime/src/...` — coder/shipper/rebaser runners parse `brief.payload.target_repo` with `unwrap_or("yg/agentry")` defaults (see `specs/concepts/agent_contract.md:178,231`)

**Shape B — `Project.repo_url: Option<String>`** (typed, partial adoption)

- `crates/orchestrator-types/src/project.rs:43-66` — `Project { slug, name, forges, default_topology, repo_url: Option<String>, base_branch: Option<String>, ... }`
- `crates/orchestrator-types/src/project.rs:54-59` — `repo_url` is documented as a **full clone URL** (`https://forge.example/owner/repo.git`), NOT shorthand
- `specs/concepts/registry.md:163-168` — declares the transition: *"Briefs without a project fall back to reading target_repo + base_branch from brief.payload — this is the transitional path until every brief carries a project."*

**Shape C — `Project.forges: Vec<String>`** (forge-prefixed shorthand)

- `crates/orchestrator-types/src/project.rs:46-47` — `forges: Vec<String>` with example `"agency:yg/qbot-core"`, `"github:yg/other-repo"`
- This is a **third** vocabulary: forge-id-prefixed shorthand, distinct from the
  bare `owner/repo` of Shape A and the full git URL of Shape B.

### Existing concept docs that mention target_repo without owning it

- `specs/concepts/agent_contract.md:167,178,231` — coder/rebaser/shipper payloads document `target_repo` as a default-valued field
- `specs/concepts/brief_contract.md:68` — invariant: *"`precursor_artifacts` in a Contract are file paths that must exist in target_repo at base_branch"*
- `specs/concepts/configuration.md:40` — `ForgeConfig.default_host` "is combined with the brief's `target_repo` to construct the token-bearing clone URL"
- `specs/concepts/intake_validation.md:6,14,19` — describes per-target_repo cfdb keyspace + extraction
- `specs/concepts/profile.md:6,9,13,43,64,66,75,92` — documents profile-fetching from target_repo
- `specs/concepts/preflight_criterion.md:27` — preflight runner reads `brief.payload.target_repo`
- `specs/concepts/registry.md:166` — the transitional clause itself

**Crucial observation:** every existing spec that mentions `target_repo` does
so as a USE site. None DECLARES it. The concept is invoked but unowned —
exactly the split-brain failure the council is meant to catch.

### Brief.rs — what's typed and what isn't

`crates/orchestrator-types/src/brief.rs:65-114` — `Brief { id, project: Option<String>, topology, payload: serde_json::Value, ... }`. The `project` field is an `Option<String>` slug; the routing-key concept (target_repo) lives only inside `payload` as untyped JSON. Brief has no typed slot for the routing key.

### Existing cfdb queries (style template)

- `.cfdb/queries/arch-ban-unwrap-in-prod.cypher` — pattern for a structural ban with `caller.is_test = false` filter
- `.cfdb/queries/arch-ban-process-exit-outside-bin.cypher` — pattern for path-allowing exclusions via `qname` regex (NOT path regex — cfdb path normalization differs across environments)
- `.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher` — third existing rule

All three use:
- `MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)` for call-site bans
- `MATCH (i:Item) WHERE i.qname =~ ...` for declaration bans
- Filter `caller.is_test = false AND cs.is_test = false` to exclude test scopes
- Comment header explaining: rationale, exemptions, expected outcome ("0 violations on a clean tree")

### Spec dialect (must conform)

- `specs/dialect.md:14-23` — markdown reader parses `##`/`###` headings as concept nodes; `- depends on:`/`- implements:` bullets as edges; ` ```rust ` blocks reserved for signatures (parsed, not yet diffed)
- `specs/dialect.md:32-43` — Rust reader parses top-level `pub struct`, `pub enum`, `pub trait`, `pub type` at root of each `.rs` file
- `specs/dialect.md:46-52` — current CI rule: every `pub` type has a heading; every heading has a matching `pub` type. Zero tolerance, no baseline.

## §3 — The contested decisions

These are NOT pre-resolved by the framing. Each lens must take a position;
synthesis resolves contested items per priority order at the bottom.

### Decision 1 — Which shape is canonical?

- **Option A:** Lift `target_repo` into a typed `pub struct TargetRepo(String)`
  newtype in `orchestrator-types`, with parsing/validation methods. Keep `Project`
  as a higher-level grouping. Migrate `brief.payload.target_repo` to a typed
  brief field over time.
- **Option B:** Canonicalize `Project.repo_url` and ban new `target_repo` payload
  uses. Existing payload reads stay as a transitional bridge with a deprecation
  rule. Captain authors briefs by referencing a project slug, not a target_repo.
- **Option C:** Both — `TargetRepo` is the routing key; `Project` is the policy
  envelope. A brief carries either a `project: ProjectSlug` (resolved server-side
  to a `Project` containing a `TargetRepo`) OR a bare `target_repo: TargetRepo`
  (for ad-hoc briefs). Banning Shape A means banning the JSON string fallback,
  not the typed concept.

### Decision 2 — What does a `TargetRepo` value contain?

Three observed shapes encode different information:
- Shape A: `"yg/agentry"` — owner/repo only; forge is implicit (config default)
- Shape B: `"https://forge.example/owner/repo.git"` — full URL; forge is explicit
- Shape C: `"agency:yg/qbot-core"` — forge-prefixed shorthand

Choices:
- **Shorthand `owner/repo`** — minimal; requires forge resolution at use site
- **Forge-qualified `forge:owner/repo`** — self-contained routing key; matches `Project.forges`
- **Structured `{ forge, owner, repo }`** — fully typed, no parsing at use sites
- **URL-as-canonical** — matches `repo_url`; loses round-trip to slug

### Decision 3 — Where does the canonical type live?

- `orchestrator-types/src/target_repo.rs` (new module — clean separation)
- `orchestrator-types/src/project.rs` (alongside `Project` — co-located with policy)
- `orchestrator-types/src/brief.rs` (alongside `Brief` — co-located with usage)

Per `clean-arch` lens priority: must live in `orchestrator-types`, not `orchestrator-runtime`. Module placement within is open.

### Decision 4 — Migration policy for the 60+ existing uses

- **Big-bang typed migration** — change `brief.payload` JSON shape; break old
  briefs. Ruled out by post-cutoff non-break-glass rule (CLAUDE.md §1).
- **Parallel typed accessor** — add `Brief::target_repo() -> Option<&TargetRepo>`
  that lazily parses `payload.target_repo`. Ban new `payload.get("target_repo")`
  call sites via cfdb; existing call sites migrate brief-by-brief.
- **Wrap, deprecate, sweep** — introduce typed wrapper, mark string accesses
  with a `#[deprecated]` attribute, fix all sites in a sweep brief, then ban.

### Decision 5 — What does the cfdb invariant set look like?

The framing's original list (every BriefDispatched has non-null target_repo,
matches a registered topology, scoped cfdb queries, etc.) was written before
the archaeology. The council should ratify, refine, or replace it. Concrete
invariants must each map to a `MATCH ... RETURN` query that returns zero rows
on the day the spec lands.

Candidate cfdb rules to consider (NOT pre-decided):
- Ban `payload.get("target_repo")` outside the typed accessor module
- Ban `payload.get("target_repo").and_then(|v| v.as_str()).unwrap_or(...)` (the
  `_unknown` fallback at `intake_validation.rs:55` — silent acceptance of
  missing routing key)
- Require a `BriefDispatched` event payload to carry a typed `target_repo`
- Ban free-form string literals matching `r"^[a-z0-9-]+/[a-z0-9-_]+$"` outside
  test fixtures (catches new ad-hoc construction)
- Ban inline `format!("https://{}/api/v1/repos/{}/{}", ...)` outside the typed
  URL builder (catches scattered URL construction)

### Decision 6 — Naming

The framing-time anti-drift call was: pick `target_repo` and ban "repo",
"tenant_id", "project_key". But after archaeology, the real homonyms are:
- `target_repo` (Shape A)
- `repo_url` (Shape B — different shape, different name, same concept)
- `forges[]` (Shape C — plural list, also different)
- `project` (slug, refers to a Project that *contains* the routing key)
- `clone_url` (in `EnsureExtractedRequest` — derived from target_repo)

The DDD lens question is whether the canonical name should be `target_repo`
(matches existing usage), `routing_target` (more semantic), `repo` (simpler),
or something else. The naming choice constrains the cfdb ban rules.

## §4 — Reference dialect template

Use `specs/concepts/brief_contract.md` and `specs/concepts/permits.md` as
style templates. They are short, declare types as `##` headings, use
`- depends on:` bullets, and include an `#### Operational invariants (not
enforced by graph-specs)` section at the bottom for prose invariants.

`specs/concepts/profile.md` is a good example of `#### Operational invariants`
section structure with multiple bullets.

## §5 — Verdict shape (each lens MUST produce)

Each lens writes `council/target_repo/<lens>.md` with three sections:

### §1 archaeology (lens-specific view)
What does this lens see in the current code, with file:line references?
Where does the lens disagree with another lens's likely reading?

### §2 proposed spec contribution
Markdown fragments the lens insists must appear in the final spec:
- Concept headings (`##` level)
- Edge bullets (`- depends on:`, `- implements:`)
- Prose invariants for the `#### Operational invariants` section
- Recommendation on Decisions 1-6 above (with rationale)

### §3 Non-negotiables
Rules the lens insists on. Mark `CONTESTED` if the lens suspects another lens
will disagree. Synthesis counts contested items — ≥3 triggers re-framing.

## §6 — Contested-resolution priority (per the original framing)

When lenses disagree on a contested item, synthesis resolves in this order:

1. **clean-arch wins on layering** — canonical type lives in `orchestrator-types`, not `orchestrator-runtime`. Non-negotiable.
2. **domain-modeler (ddd-specialist) wins on identity shape** — single canonical type definition, not parallel string aliases. Wins Decision 1 if contested.
3. **security/multi-tenant-permit wins on permit-scope coupling** — no escape hatches, even for self-host. Wins Decision 5 invariants if contested.
4. **agentry-expert wins on brief-verb format** — must match `docs/dogfood-protocol.md` exactly. Wins Decision 4 migration verbs if contested.
5. **anti-drift/naming wins on naming** — pick one term and ban the others via cfdb. Wins Decision 6 if contested.
6. **graph-specs-expert wins on dialect compliance** — `##` headings, `- depends on:` bullets, `status: draft` frontmatter (per skill template). Always non-negotiable.
7. **cfdb-expert wins on ban-rule shape** — every invariant maps to a query that returns zero on the day it lands. No baselines. Always non-negotiable.

## §7 — Out-of-scope guardrails

The council MUST NOT:
- Author Captain role-runner code (separate council)
- Author Gateway crate (separate council)
- Author credential resolver implementation (deferred to permit_scope council)
- Author external-project topologies in `seed.rs` (deferred to topology council)
- Propose a big-bang migration that breaks existing briefs (CLAUDE.md no-break-glass)
- Author baseline files, allowlists, or ratchets (CLAUDE.md ban-rule discipline)

The council MUST produce:
- `specs/concepts/target_repo.md` (the canonical concept doc)
- A list of cfdb ban rules with their query bodies (one `.cypher` block per rule)
- A brief-verb section with `CREATE`/`UPDATE` verbs ready for dispatch into
  `agentry-self-host-v0`, per `docs/dogfood-protocol.md` brief skeleton
- A migration plan: which existing call sites change in which subsequent brief

## §8 — Tier-1 binary triggers

N/A — agentry does not yet ship a Tier-1 trigger binary for graph-specs. Lens
selection is operator-supplied (the seven listed below), not binary-driven.

## §9 — Lens roster

1. **clean-arch** — hexagonal layering, port purity, dependency direction
2. **ddd-specialist** (domain-modeler) — DDD ownership, single canonical definition, bounded-context test, ubiquitous language
3. **cfdb-expert** — ban-rule shape, zero-baseline discipline, cypher patterns
4. **graph-specs-expert** — concept doc shape per `specs/dialect.md`, anti-drift gate, arch-check.sh integration
5. **agentry-expert** — brief verbs, dogfood protocol, runtime invariants
6. **security/multi-tenant-permit** — target_repo as credential-scope and blast-radius key
7. **anti-drift/naming** — screaming-arch, split-brain prevention, single-source-of-truth for routing key

Per CLAUDE.md §2b, lenses are spawned via `TeamCreate`, not parallel `Agent`
calls. Each lens is a team member operating within the team's shared scope;
parallel isolation is provided by the team boundary.
