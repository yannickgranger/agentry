# graph-specs-expert lens verdict — target_repo

## §1 — Archaeology (graph-specs view)

### What the agentry parser actually does

`specs/dialect.md` is the authoritative parser spec. The Rust reader in
`graph-specs` (pinned at `.cfdb/graph-specs.rev`) walks `specs/concepts/*.md`
and `crates/**/*.rs`. Per `specs/dialect.md:14-23` and `:32-43`:

- **Markdown side** — only `##` (h2) and `###` (h3) headings become concept
  nodes. Heading text is normalised: inline backticks stripped, whitespace
  trimmed, generic parameters removed.
- **Rust side** — only top-level `pub struct`, `pub enum`, `pub trait`,
  `pub type` declarations at the root of each `.rs` file. Items inside
  `pub mod foo { ... }`, items gated by `#[cfg(test)]`, non-`pub` items, and
  bare `pub fn`/`pub const` are NOT concept nodes.
- **Gate** — concept-level equivalence in both directions, zero tolerance,
  no baseline (`specs/dialect.md:46-52`, `scripts/arch-check.sh:14-15`,
  `.gitea/workflows/arch.yml:8-9`).

### What the parser does NOT do (verified empirically against 30 specs)

I grepped every file in `specs/concepts/`. Findings:

- **No frontmatter is ever used.** Zero specs open with `---`. The
  RFC-034 v3.3 `status: draft` frontmatter convention does NOT exist in
  agentry — `dialect.md` makes no mention of frontmatter, and adding one
  would introduce a heading-less prefix that the parser would simply skip
  (it scans line-by-line for `^## `/`^### `).
- **`> Status: **draft**` is plain blockquote prose, not parsed.** It's
  used in `brief_contract.md:3`, `profile.md:3`, `brief_classification.md:3`,
  `reviewer_fence.md:3`, etc. as a human-readable status note. It does NOT
  suppress concept-level equivalence — it has no parser meaning.
- **No spec uses `### ` (h3) for concept nodes.** Every spec I checked uses
  `##` for concepts and `####` for "operational invariants" / sub-prose. h3
  is unused convention. Treat h3 the same as h2 (it WILL create a concept
  node), but stick to h2 for consistency.
- **`#### Operational invariants` is silently ignored** because dialect.md
  only parses `##` and `###` — `####` is in the explicitly-ignored set
  (`specs/dialect.md:27-29`). This is the established prose-escape hatch.
  `brief_contract.md:64`, `profile.md:73`, `secrets.md`, etc. all use it.
- **`## Context Mapping` is NOT a reserved heading in agentry.** No spec
  uses it. The dialect has no exemption list. Adding `## Context Mapping`
  to `target_repo.md` would create a concept node demanding a matching pub
  type called `ContextMapping` — which would fail the gate. The RFC-034
  v3.3 reservation is template-side, not parser-side.
- **HTML alias comment blocks are not used.** No spec contains `<!-- ` blocks.
  Adding one is harmless (parser ignores HTML per `dialect.md:27-29`) but
  has no semantic effect.

### Concept-level equivalence picture for what target_repo.md will declare

Per `target.md:96-110` (Decision 1) the council will likely land a `TargetRepo`
type, possibly an enum-shaped value, plus accessor surface. The two existing
spec files that touch this concept (and the pub types they map to today):

- `specs/concepts/brief_contract.md` declares 4 `##` headings — all map 1:1
  to pub types in `crates/orchestrator-types/src/contract.rs`: `Contract`,
  `Assertion`, `AssertionAnchor`, `AssertionId` (verified by reading both
  files).
- `crates/orchestrator-types/src/brief.rs` exposes `Brief`, `BriefId`,
  `Budget`, `EscalationMode`, `Payload`, `RedeployTarget`. Note: `Payload`
  is a `pub type Payload = serde_json::Value;` — currently declared as a
  concept by some spec, OR the gate would already be red. (User can verify
  with `graph-specs check`; not my job to run it.)
- `crates/orchestrator-types/src/project.rs` exposes `Project`, `ProjectSlug`,
  `StandingOrders`. `repo_url`/`base_branch` are FIELDS on `Project`, not
  pub types — they create no concept nodes and need no headings.

### The agentry-specific surprise

The gate runs before any council deliverable lands. **Any `##` heading you
write in `specs/concepts/target_repo.md` MUST have a matching pub type in
`crates/orchestrator-types/src/` _on the same merge commit_.** There is no
way to land a spec-only PR that introduces a heading whose pub type "comes
later" — graph-specs will fail CI on the spec PR. This forces the migration
plan (Decision 4) to either:

- (a) Land spec + types in the same brief (one PR), or
- (b) Land the types first in a precursor brief and the spec in a follow-up.

Option (a) is what `brief_contract.md` did (and what every successfully
landed `> Status: draft` spec did — the prose says "schema landed in I/2a"
but the pub types ARE present, the "draft" tag is purely about downstream
wiring not yet existing).

## §2 — Proposed spec contribution

Skeletal markdown shape of `specs/concepts/target_repo.md` — annotated.

````markdown
# Target repo

> Status: **draft**. Council-authored 2026-05-09 to canonicalize the routing
> key currently scattered across `brief.payload.target_repo: String`,
> `Project.repo_url: Option<String>`, and `Project.forges: Vec<String>`.
> Type lands in this brief. Migration of the 60+ existing call sites
> proceeds brief-by-brief per Decision 4; new ad-hoc construction is
> banned by the cfdb rules in `.cfdb/queries/arch-ban-target-repo-*.cypher`.

`target_repo` names the repository a brief acts on. It is the routing key
for the daemon, the cfdb keyspace selector, the credential-scope key, the
workspace-mount target, and the forge-URL source. Until this spec, the
concept was invoked in seven other concept docs but DECLARED in none —
`brief.payload.target_repo` was a bare `serde_json::Value::get("target_repo")`
read with `.unwrap_or("_unknown")` fallback. This spec declares the canonical
type and the lifecycle of its in-flight migration.

## TargetRepo

Newtype wrapper for the routing key. Carries the canonical string form
(`owner/repo`, per Decision 2). Construction goes through a fallible
parser that rejects malformed input (empty owner, empty repo, embedded
`/` in repo segment); existing free-form string construction is banned
outside the `target_repo` module by `.cfdb/queries/arch-ban-target-repo-*.cypher`.

- depends on: TargetRepoParseError

## TargetRepoParseError

Typed error returned by `TargetRepo::parse`. Variants distinguish empty
owner, empty repo, malformed slash structure, and forbidden characters.
The error is wrapped by callers that need to attach context (e.g.
`ProfileFetchError::MalformedTargetRepo` already does this for
`profile.rs`).

- depends on: Error

#### Brief.payload.target_repo migration field (transitional)

For the duration of the migration window, `Brief::payload.target_repo`
remains a JSON string read via `serde_json::Value::get`. New code MUST
NOT read this field directly; instead it goes through
`Brief::target_repo() -> Option<TargetRepo>` (added in this brief), which
parses the payload JSON into a `TargetRepo` lazily. The cfdb rule
`arch-ban-payload-target-repo-direct-read.cypher` rejects any new call
site outside the typed accessor module.

#### Operational invariants (not enforced by graph-specs)

- A `TargetRepo` is constructed by exactly one path: `TargetRepo::parse`
  or its serde `Deserialize` impl (which delegates to `parse`). The
  cfdb rule banning free-form construction is the structural guard.
- `Brief::target_repo()` returns `None` if the brief carries no
  `target_repo` payload field AND no resolved `Project` carrying one.
  The daemon logs a WARN at intake on `None` (Decision 4 — the
  `_unknown` silent fallback at `intake_validation.rs:53` is removed
  in the same brief).
- The `Project` envelope owns the policy view of a target_repo;
  `Project.repo_url` is the FULL clone URL (e.g.
  `https://forge.example/owner/repo.git`) and is derived from
  `(forge_config.default_host, target_repo)` at use time. `repo_url`
  and `target_repo` are NOT independent fields — when both are present
  on a Project, the URL must be consistent with the routing key
  (validated at config-load time in a follow-up brief; not in this one).
- `Project.forges: Vec<String>` is a separate concern: the forge IDs
  the project participates in, as forge-prefixed shorthand
  (`agency:yg/qbot-core`). It is NOT a list of `TargetRepo` values — it
  is a list of forge-routing hints per the existing `project.rs:46-47`
  semantics.
- The `_unknown` fallback at `intake_validation.rs:55` is REMOVED in
  this brief. A brief with no target_repo and no project that resolves
  to one is rejected at intake with `IntakeError::MissingTargetRepo`.
- `sanitize_target_repo_slug` (`anchor_resolver.rs:50`) becomes a method
  on `TargetRepo` (`fn slug(&self) -> String`) — the existing function
  is replaced by the method call site-by-site in follow-up briefs;
  the free function is marked `#[deprecated]` and banned for new uses
  by cfdb.
````

### Pub-type-landing schedule (Decision 4 — graph-specs view)

The following pub types MUST exist in `crates/orchestrator-types/src/` ON
the merge commit that lands `specs/concepts/target_repo.md`:

| Concept heading | Pub type | Crate path | Status when spec lands |
|---|---|---|---|
| `TargetRepo` | `pub struct TargetRepo` | `orchestrator-types/src/target_repo.rs` (new) | NEW in this brief |
| `TargetRepoParseError` | `pub enum TargetRepoParseError` | `orchestrator-types/src/target_repo.rs` (new) | NEW in this brief |

The two `####` sub-sections (`Brief.payload.target_repo migration field`
and `Operational invariants`) create NO concept nodes and need no pub
types — `####` is in the parser's ignore set per `dialect.md:27-29`.

The brief that lands this spec MUST be a single PR carrying:

1. `crates/orchestrator-types/src/target_repo.rs` (new module + 2 pub
   types) and the `pub mod target_repo;` + `pub use` in `lib.rs`.
2. `specs/concepts/target_repo.md` (this spec).
3. The `Brief::target_repo()` accessor on `Brief` (a `pub fn` — does
   NOT create a concept node).
4. The cfdb queries (cfdb-lens deliverable) — they live in `.cfdb/queries/`,
   parsed by cfdb, not graph-specs.

NO precursor brief is needed for graph-specs purposes. Splitting the
spec from the types into two PRs would FAIL CI on the spec-only PR.

### Cross-document anchor updates (none required by graph-specs)

graph-specs does NOT enforce cross-document references — it only checks
heading↔pub-type equivalence per file. The seven other concept docs that
mention `target_repo` (per `target.md:55-63`) do NOT need anchor updates
to satisfy the gate. They MAY be updated for human readability in a
follow-up boy-scout brief, but that is not gate-driven.

### arch-check.sh / arch.yml integration (no changes needed)

`scripts/arch-check.sh` already runs `graph-specs check --specs
specs/concepts/ --code crates/` blanket — no per-file allowlist, no
exclusion. The new spec is picked up automatically. No workflow change
is needed when this spec lands. cfdb rules will land in
`.cfdb/queries/*.cypher` and are also picked up by the existing
`compgen -G ".cfdb/queries/*.cypher"` glob in `arch-check.sh:23`.

### Recommendation on Decisions 1-6 (graph-specs view)

- **Decision 1 (canonical shape)** — graph-specs is neutral on Option A vs
  B vs C; it cares only that whatever lands has heading↔pub-type 1:1. C
  (both TargetRepo + Project as separate concepts) creates two pub types
  and two headings, which is fine. **Defer to ddd-specialist on the
  semantic call; graph-specs imposes no constraint here.**
- **Decision 2 (TargetRepo value contents)** — neutral. The pub-type
  surface is the same regardless of internal representation
  (`pub struct TargetRepo(String)` vs `pub struct TargetRepo { owner:
  String, repo: String }`). Both produce one heading + one pub type.
- **Decision 3 (module placement)** — graph-specs scans `crates/**/*.rs`
  recursively, so `orchestrator-types/src/target_repo.rs` (new module)
  is fine. NOTE: a sub-module `pub mod target_repo` inside `project.rs`
  would HIDE the `pub struct TargetRepo` from the parser (per
  `dialect.md:42` — items nested inside `pub mod foo {}` are ignored).
  Therefore: **`target_repo.rs` as a top-level module file is the only
  graph-specs-safe placement.** This is a hard constraint — co-locating
  in `project.rs` via `pub mod target_repo {}` would silently make
  `TargetRepo` invisible to the gate, causing the spec heading to fail.
- **Decision 4 (migration policy)** — see "Pub-type-landing schedule"
  above. **The spec and its declared pub types MUST land in a single
  brief.** All 60+ existing call sites continue to work (they read
  JSON payload string fields, not the typed accessor) until they
  migrate. The cfdb ban rules block NEW direct reads, not existing
  ones — and since "ban with zero violations on day one" requires the
  ban-rule landing brief to also fix all existing violations, the
  migration sequence is:
  1. Brief A: spec + TargetRepo type + Brief::target_repo() accessor.
  2. Brief B: cfdb ban rule for direct payload reads + a sweep of all
     existing read sites to use the accessor (this is a large brief —
     `feedback_brief_sizing.md` says split if cascading; this likely
     splits into B1 [intake_validation], B2 [redis_io], B3
     [anchor_resolver], B4 [role-runtime coder/shipper/rebaser]).
  3. Brief C: cfdb ban for `_unknown` fallback construction.
- **Decision 5 (cfdb invariants)** — out of scope for graph-specs lens.
  Defer to cfdb-expert.
- **Decision 6 (naming)** — graph-specs is neutral on the human-readable
  name; it cares only that the spec heading text normalizes to the same
  string as the pub type identifier (case-insensitive after backtick
  strip). `## TargetRepo` ↔ `pub struct TargetRepo` works. `## Target
  repo` (with a space) would NOT match `TargetRepo` — heading text is
  normalised but identifier matching is exact. **Recommend `## TargetRepo`
  (single CamelCase token) to guarantee match.**

## §3 — Non-negotiables

1. **Every `##` heading in `target_repo.md` MUST have a matching
   `pub struct/enum/trait/type` at the root of a `.rs` file in
   `crates/orchestrator-types/src/` ON THE SAME MERGE COMMIT.** No
   exceptions. There is no frontmatter, no `status: draft` mechanism,
   no per-doc allowlist that would let a heading land without its
   pub type. Verified by reading `specs/dialect.md` and `arch-check.sh`.
   Non-negotiable.

2. **`TargetRepo` MUST live in a top-level module file
   (`crates/orchestrator-types/src/target_repo.rs`), NOT inside
   `pub mod target_repo {}` in another file.** The dialect parser
   (`dialect.md:42`) explicitly ignores items nested in `pub mod`
   blocks. Co-locating in `project.rs` via a nested `pub mod` would
   silently make `TargetRepo` invisible and fail the heading↔pub-type
   gate. Non-negotiable. **CONTESTED with clean-arch-lens** if they
   propose nesting under a `project` module.

3. **`#### Operational invariants` is the ONLY safe place for prose
   that describes invariants in this spec.** `#` (h1) is the title and
   per `dialect.md:27-29` is in the ignored set; `##`/`###` create
   concept nodes; `####+` is ignored. Use h2 for types only, use h4
   for prose. Non-negotiable.

4. **Do NOT add `## Context Mapping` as a heading.** No agentry spec
   uses it; the parser has no exemption list; it would create a
   concept node demanding a `ContextMapping` pub type. If the
   ddd-specialist lens recommends a Context Mapping section,
   downgrade it to `#### Context Mapping` (prose) or split into
   `## ` headings each backed by a real pub type. **CONTESTED with
   ddd-specialist** if they insist on the RFC-034 v3.3 `## Context
   Mapping` reservation — that template was written for the
   reference graph-specs implementation; agentry's parser does not
   honor it.

5. **The spec heading text MUST normalize to the pub type identifier
   exactly (case-sensitive, post-backtick-strip, post-generic-strip).**
   `## TargetRepo` matches `pub struct TargetRepo`. `## Target Repo`
   (with space) does NOT match. Use single CamelCase tokens for type
   headings. Non-negotiable.

6. **The spec lands in a brief that ALSO carries the new pub types AND
   does NOT split the spec from the type module.** A spec-only PR
   would fail `graph-specs check` on CI. Brief sizing per
   `feedback_brief_sizing.md` allows splitting the SUBSEQUENT call-site
   migration briefs, but the spec + type module is one atomic landing.
   Non-negotiable.

7. **No HTML aliases comment block, no frontmatter.** RFC-034 v3.3's
   `<!-- aliases: ... -->` and `--- status: draft ---` mechanisms are
   not parsed by agentry's graph-specs. Adding them is harmless (HTML
   and pre-`##` content are silently ignored) but also pointless and
   misleading — readers may believe the agentry parser honors them
   when it does not. Non-negotiable: do not add them; they create false
   expectations that will rot. **CONTESTED if any other lens proposes
   adding the RFC-034 v3.3 alias block** — verify against `dialect.md`
   first.

8. **No precursor spec brief is needed.** Other lenses (especially
   ddd-specialist or anti-drift/naming) may propose a "rename pass" or
   "introduce concept first, declare type later" sequence. graph-specs
   forbids this — type and heading land together or not at all. The
   60+ call-site migrations are post-spec, not pre-spec. **CONTESTED
   with anti-drift/naming** if they propose a "rename target_repo to
   routing_target across the codebase first, then land the spec"
   sequence — that splits the heading from the type by definition.
   Non-negotiable.

9. **`scripts/arch-check.sh` and `.gitea/workflows/arch.yml` need NO
   changes when this spec lands.** They already glob `specs/concepts/`
   and `.cfdb/queries/`. If any lens proposes a workflow patch as part
   of the council deliverable, push back: it's evidence of
   misunderstanding the gate. Non-negotiable.

CONTESTED count: 4 (items 2, 4, 7, 8).
