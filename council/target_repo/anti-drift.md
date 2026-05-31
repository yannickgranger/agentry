# anti-drift / naming lens verdict — target_repo

## §1 — Archaeology (drift inventory)

### Homonym surface — every name a developer has reached for to mean "the
### repository this brief acts on" (or to mean a strict subset/superset of
### that concept).

The grep over `specs/`, `crates/`, `docs/` returned ~250 hits across these
distinct lexemes. I list every one I found, where it lives, and whether it
is the same concept or a related-but-different concept.

#### A. Same concept, different encodings

1. **`target_repo` (bare `owner/repo` string)** — dominant. Found in:
   - `crates/orchestrator-runtime/src/intake_validation.rs:53,63,77,91` —
     `EnsureExtractedRequest.target_repo: String`, payload accessor
   - `crates/orchestrator-runtime/src/anchor_resolver.rs:25-51` —
     `for_target_repo`, `sanitize_target_repo_slug` (canonical slug derivation)
   - `crates/orchestrator-runtime/src/redis_io.rs:358,382-467` — parser,
     validator, `MalformedTargetRepo` error variant
   - `crates/orchestrator-runtime/src/daemon.rs` — 30+ accesses across
     dispatch, lifecycle, and resolver wiring
   - `crates/orchestrator-runtime/src/captain_new_spec.rs:9,15` and
     `crates/orchestrator-runtime/src/bin/captain.rs:40,113,229,…` —
     captain CLI flag (`--target-repo`) plus help text "Forge shorthand
     for the target repo, e.g. `yg/agentry`"
   - `crates/agentry-role-runtime/src/**` — every role runner
     (planner, pr_rebaser, shipper, ci_watcher, preflight_criterion,
     auditor) reads `brief.payload.target_repo` with
     `unwrap_or("yg/agentry")` defaults (~30 hits)
   - `crates/coder-precommit/src/git_operator.rs:32,228,238` and
     `crates/coder-precommit/src/bin/git_op_push.rs:46,55` — coder
     pre-commit binary's git-op wrapper consumes `target_repo`
   - `specs/concepts/agent_contract.md:167,178,231` —
     `PlannerPayload.target_repo`, `RebaserPayload.target_repo`,
     `ShipperPayload.target_repo` documented on the concept side
   - `specs/concepts/profile.md:6,9,13,43,64,66,75,92` — Profile fetched
     "from each target_repo"
   - `specs/concepts/registry.md:166` — the explicit transitional clause
   - `specs/concepts/configuration.md:40` — combined with
     `ForgeConfig.default_host` to construct the clone URL
   - `specs/concepts/intake_validation.md:6,14,19` — per-target_repo
     keyspace + extraction
   - `specs/concepts/preflight_criterion.md:27` — preflight reads it
   - `docs/dogfood-protocol.md:192` — example brief skeleton's
     `payload.target_repo: "yg/agentry"`
   - `docs/substrate-isolation-and-profile.md:4,10,17,31,192,218` —
     operator-facing handbook leans on `target_repo` consistently
   - `docs/captain-doctrine.md:77,81` — captain doctrine references it
   - `CLAUDE.md` (project) — the brief-skeleton example uses
     `target_repo` in the verb body
   - **Tests** carrying the literal field name across ~12 files in
     `crates/*/tests/`.

2. **`repo_url` (full git clone URL — `https://forge.example/owner/repo.git`)** —
   typed, partial adoption. Found in:
   - `crates/orchestrator-types/src/project.rs:54-66` —
     `Project.repo_url: Option<String>` (the typed field), documented
     as "full clone URL"
   - `crates/orchestrator-runtime/src/workspace.rs:5,113-300` — 18 hits;
     `derive_org_repo(repo_url) -> (org, repo)`,
     `ensure_bare_clone(repo_url, root)`, full-URL plumbing through the
     bare-clone allocator
   - `crates/orchestrator-runtime/src/daemon.rs:1329-1349` — daemon
     constructs `repo_url` from `target_repo` + `forge_host` and hands
     it to `ensure_bare_clone`
   - `crates/orchestrator-runtime/src/dashboard.rs:916` — dashboard
     surface
   - `specs/concepts/registry.md:163-168` — declared on `Project`
   - `specs/concepts/execution.md:53` — referenced
   - **Tests**: `project_test.rs`, `workspace_test.rs`,
     `lifecycle_failed_cleanup.rs`

3. **`forges: Vec<String>` (forge-prefixed shorthand list, e.g.
   `"agency:yg/qbot-core"`)** — third encoding. Found in:
   - `crates/orchestrator-types/src/project.rs:46-47` — `Project.forges`
   - `crates/orchestrator-runtime/src/config.rs:81` — forge config layer
   - `crates/orchestrator-dashboard/src/main.rs:845,900` — dashboard
   - `specs/concepts/profile.md:99`, `specs/concepts/registry.md:212`
   - **Tests** in `project_test.rs`, `profile_fetch_test.rs`

4. **`clone_url` (derived/synonym of `repo_url`)** — Found in:
   - `crates/orchestrator-runtime/src/intake_validation.rs:65,115` —
     `EnsureExtractedRequest.clone_url`
   - `crates/orchestrator-runtime/src/daemon.rs:196,207` — derived
     value passed alongside `target_repo` to the extractor
   - `crates/orchestrator-runtime/tests/ensure_target_extracted_test.rs:21,45,61`
   - `specs/concepts/intake_validation.md:22`

#### B. Related-but-different concepts — must NOT be aliased to the routing key

5. **`project` / `Project` / `ProjectSlug`** — a higher-level grouping. A
   Project *contains* a routing key (`Project.repo_url`) plus standing
   orders, budget, default topology. This is a SUPERSET, not a synonym.
   - `crates/orchestrator-types/src/project.rs:14,43-66` — `ProjectSlug`,
     `Project`
   - `crates/orchestrator-types/src/brief.rs:71` — `Brief.project:
     Option<String>` (already a slug-shaped routing reference; resolves
     to a `Project` server-side)
   - `specs/concepts/registry.md:147,157` — declared

6. **`repo_name`** — derived value (`name` half of `org/name`). Found in:
   - `crates/orchestrator-runtime/src/workspace.rs:254-255` — output
     of `derive_org_repo`
   - `crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs:80,140-217,277-278`
   - `crates/agentry-role-runtime/src/bin/shipper_runner.rs:24,93,269-270,307`
   - `crates/agentry-role-runtime/src/shipper_runner.rs:269-270`

   This is a derived part, not a synonym — keep it as a derivation
   accessor on the canonical type.

7. **`tenant`** — appears only in archived narrative docs:
   - `docs/PROPOSAL.md:36` and `docs/archaeology/synthesis/proposal.md:36`
   - **NOT in any code or spec.** Narrative aspiration only.

#### C. Names I expected to find but did NOT

- `routing_target` — zero hits
- `routing_key` — zero hits
- `repo_slug` — zero hits
- `target_slug` — zero hits
- `workspace_repo` — zero hits
- `project_repo` — zero hits
- `forge_repo` — zero hits
- `repo_id` — zero hits
- `target_owner` — zero hits

This is significant: every "fresh / more semantic" candidate is unattested.
Picking one would be a top-down rename against zero adoption.

### Score card — six candidates against four criteria

Scale: ✅ strong / 🟨 partial / ❌ weak.

| Candidate | Operator vocab match | Screaming-arch clarity | Shape-agnostic | Ubiquitous-language match |
|---|---|---|---|---|
| `target_repo` | ✅ ~250 hits, every operator doc | 🟨 "target" obscures it; reads as adjective | ✅ does NOT presume URL/struct/forge-prefix | ✅ what humans say in commits, briefs, dashboards |
| `repo_url` | 🟨 used but only in workspace/Project paths | ❌ presumes the URL encoding | ❌ pre-commits to Shape B | 🟨 used by typed-data path, not by operators |
| `forges` (plural) | ❌ rarely used outside Project | ❌ plural list, not the routing key | ❌ pre-commits to Shape C | ❌ inverted shape (1:N forges per project, not the per-brief target) |
| `repo` | ❌ never used standalone | 🟨 short, but ambiguous (which repo?) | ✅ | ❌ would be confusing — every code site has *a* repo |
| `routing_target` | ❌ zero attestations | ✅ semantically precise | ✅ | ❌ no human says this |
| `project_repo` | ❌ zero attestations | 🟨 implies a Project owns it (sometimes false — project is `null`) | 🟨 conflates with `Project` superset | ❌ |

`target_repo` wins on three of four criteria. The one weakness
(screaming-arch clarity: "target" reads like an adjective) is real, but
it is dominated by the cost of renaming ~250 attested sites — and any
rename loses operator-vocabulary adoption that took 50+ briefs to build.

### Independent reading vs. ddd-lens (deferred)

I have not read other lens verdicts. My independent reading of "what
ubiquitous language would a domain modeller pick":

- `target_repo` already IS the ubiquitous language as practiced. Every
  brief author types `target_repo`, every operator doc uses it, every
  role runner reads `brief.payload.target_repo`. The DDD principle
  ("name things the way the people who use them name them") therefore
  votes `target_repo`, not against it.

- The DDD lens MAY argue for a fresh name like `routing_target` on
  semantic-purity grounds. I disagree pre-emptively: in DDD, ubiquitous
  language is descriptive of the domain as it exists, not prescriptive
  of how a modeller wishes it were spoken. The community already speaks
  `target_repo` in its commits and chat — that IS the ubiquitous form.

### Independent reading vs. agentry-expert (deferred)

I have not read agentry-expert's verdict either. My pre-emptive read:

- agentry-expert will likely defend `target_repo` strongly because the
  brief wire format already encodes it that way and the no-break-glass
  rule (CLAUDE.md §1) forbids breaking dispatched briefs.

- We will agree on the canonical name; we may diverge on Decision 4
  (migration policy) — the agentry-expert lens may want a longer
  deprecation window for tests carrying string literals than I do.

## §2 — Proposed spec contribution

### Aliases comment block (mandatory at top of `specs/concepts/target_repo.md`)

```markdown
<!-- aliases:
  - repo_url           # full-URL encoding; same concept, encoded differently. Lives on Project as a typed Option<String>; routing key still flows as `target_repo` slug.
  - clone_url          # derived from target_repo + forge_host. Adapter-layer artifact, never the canonical name. Constructed at the boundary, not propagated.
  - forges             # Vec<String> on Project (forge-prefixed shorthand list). Different shape (1:N), different concept (project's known forges, not per-brief routing). NOT a synonym; do not collapse.
  - repo_name          # derived "name" half of `org/name`. Accessor on the canonical type, not a separate field.
  - repo               # standalone "repo" is forbidden — too ambiguous (every code site has "a" repo). Always qualify as `target_repo`.
  - routing_target     # unattested candidate considered and rejected — semantic-purity loses to operator-vocabulary entrenchment.
  - routing_key        # ditto.
  - repo_slug          # unattested. The slug is a sanitization derivation (sanitize_target_repo_slug), not a parallel name.
  - target_slug        # ditto.
  - workspace_repo     # unattested.
  - project_repo       # unattested AND wrong (briefs MAY have project=null).
  - forge_repo         # unattested.
  - repo_id            # unattested.
  - target_owner       # the owner half is a derivation of target_repo (parse_target_repo returns (owner, repo)). Never a parallel name.
  - tenant / tenant_id # appears only in docs/PROPOSAL.md narrative; NOT in code or live specs. Forbidden in new code.
  - project            # related-but-different. A Project is a SUPERSET (slug + standing orders + budget + repo_url + base_branch). Briefs may carry `project: ProjectSlug` OR a bare `target_repo`; when both are present, project wins (canonical resolver). NOT an alias of target_repo.
-->
```

### Canonical name decision (Decision 6)

**Choose `target_repo`.** One paragraph of justification:

> Operator-vocabulary entrenchment dominates every other criterion. Every
> brief skeleton, every captain CLI flag, every operator handbook, every
> role-runner payload, and every commit message in the last 60+ briefs
> reaches for `target_repo`. The screaming-arch weakness (`target` reads
> as an adjective) is real but compensable in prose — the `target_repo`
> spec opens with one sentence ("the repository a brief acts on") that
> resolves the ambiguity. Renaming would burn ~250 attested sites,
> require a sweep brief that itself becomes a synchronization point for
> every concurrent dogfood brief, and lose the ubiquitous-language
> property that took an entire bootstrap epic to establish. The minor
> screaming-arch loss is a price worth paying.

### Naming invariants subsection

Insert under `#### Operational invariants (not enforced by graph-specs)`
in `target_repo.md`:

```markdown
- **One canonical name in NEW code: `target_repo`.** Every newly-added
  field, function parameter, struct field, JSON key, CLI flag, env var,
  Redis key segment, log field, dashboard column, and prose mention that
  refers to "the repository a brief acts on" MUST use `target_repo`.
  Variants like `repo`, `target`, `repo_slug`, `project_repo`,
  `routing_target` are forbidden in new code and ban-ruled in cfdb.

- **Existing deprecated names live until removal, NOT forever.**
  `Project.repo_url` is the only typed-data alias retained — it encodes
  the URL form, distinct from the slug form `target_repo` carries. It
  is renamed to `Project.repo_clone_url` (still URL-encoded, but the
  name no longer competes with the routing-key concept) in a follow-up
  brief; the rename leaves `target_repo` as the unambiguous routing-key
  vocabulary.

- **Operator-facing surfaces use the canonical name without exception.**
  CLI flags (`--target-repo`), brief verb bodies in
  `docs/dogfood-protocol.md` examples, captain doctrine prose, PR
  templates, and dashboard column headers all read `target_repo`. The
  `captain new-brief --target-repo yg/agentry` form is the exemplar.

- **Derivations are accessors, not parallel names.** `(owner, repo)`
  from `parse_target_repo`, the sanitized slug from
  `sanitize_target_repo_slug`, the `repo_name` consumed by ci_watcher,
  and the `clone_url` constructed at the dispatch boundary are all
  derivations of the single canonical `target_repo` value — they are
  computed at use sites, never stored as a parallel field on the brief
  or on Project.

- **`Project` is a SUPERSET, never a synonym.** A `Project` carries a
  routing key (its `repo_url`, in the canonical resolver, normalized
  back to the `target_repo` form for routing) plus standing orders,
  budget, default topology. The `Brief.project: Option<ProjectSlug>`
  field is a server-side resolution hint; the routing key extracted
  from it is still a `target_repo`. Saying "the project" when meaning
  "the routing key" is forbidden in prose.

- **Forge prefix is NOT part of the canonical form.** Shape C
  (`agency:yg/qbot-core` on `Project.forges`) is a project's
  declaration of which forges it lives on — a 1:N enumeration, NOT
  the per-brief routing key. The forge selected for a given brief is
  resolved at dispatch time by `ForgeConfig.default_host` + project
  membership; it is not encoded inside `target_repo`.
```

### Specific renames to propose (cascading from naming choice)

Each rename is a separate follow-up brief, not part of `target_repo.md`
itself:

1. **`Project.repo_url` → `Project.repo_clone_url`** (rationale:
   disambiguate from "the routing-key concept named `target_repo`" — the
   field still holds a URL but its name no longer competes for the
   routing-key vocabulary). Coordinate with workspace.rs renames.
2. **`workspace::derive_org_repo(repo_url: &str)` →
   `derive_org_repo(repo_clone_url: &str)`** — parameter rename to
   match.
3. **`ensure_bare_clone(repo_url, root)` →
   `ensure_bare_clone(repo_clone_url, root)`** — parameter rename.
4. **`EnsureExtractedRequest.clone_url`** — RENAME-OPTIONAL. Internal
   to the extractor; can stay as `clone_url` since it is unambiguously
   "the URL we git clone from" and never appears in operator docs.
   No churn for negligible gain.
5. **`Project.forges: Vec<String>`** — KEEP. Different concept (1:N
   forge-prefixed enumeration); the canonical concept doc must declare
   it explicitly NOT a synonym to prevent future confusion.

### Recommendation on Decisions 1–5 (anchored on Decision 6)

Decision 6 already chosen: **`target_repo`**. Cascading effects:

- **Decision 1 (which shape is canonical):** **Option C — both, with
  clarified roles.** Lift `target_repo` into a typed
  `pub struct TargetRepo(String)` newtype; this is the per-brief
  routing key. Keep `Project` as the higher-level policy envelope
  carrying its own `repo_clone_url` (renamed from `repo_url`). Briefs
  carry `Brief.project: Option<ProjectSlug>` OR `Brief.target_repo:
  Option<TargetRepo>`; when project is present, the resolver derives
  the `TargetRepo` from `Project.repo_clone_url`. This avoids the
  big-bang break and gives the canonical resolver a single pinch point.
  The transitional `payload.get("target_repo")` accessor is preserved
  but ban-ruled outside the typed accessor module.

- **Decision 2 (what does a `TargetRepo` value contain):**
  **Shorthand `owner/repo`.** Matches every operator doc, brief
  example, and CLI flag. Forge selection is a separate concern resolved
  via `ForgeConfig.default_host` + per-project forge enumeration. The
  `forge:owner/repo` shape (Shape C) stays bound to `Project.forges`
  as a project-level enumeration, NOT to the per-brief routing key.
  Rationale for not picking `forge:owner/repo` as the canonical:
  every existing brief uses bare `owner/repo`, and the no-break-glass
  rule forbids invalidating dispatched briefs.

- **Decision 3 (where the canonical type lives):**
  **`crates/orchestrator-types/src/target_repo.rs`** — a new module.
  Co-locating with `Brief` (`brief.rs`) reads as "target_repo is part
  of brief schema," but it is consumed by Project, anchor_resolver,
  intake_validation, redis_io, dashboard, every role runner — far
  beyond brief.rs. Co-locating with `Project` (`project.rs`) reads as
  "target_repo is owned by Project," but Project is one consumer
  among many. A standalone module makes the routing key a first-class
  concept.

- **Decision 4 (migration policy):** **Parallel typed accessor.** Add
  `Brief::target_repo() -> Option<&TargetRepo>` that lazily parses
  `payload.target_repo` (preserves wire compatibility — no JSON
  reshuffle, no break-glass risk). Ban-rule new
  `payload.get("target_repo")` call sites via cfdb; existing call
  sites migrate brief-by-brief in a sweep, not a big-bang. The
  `_unknown` fallback at `intake_validation.rs:55` is a SEPARATE
  cfdb ban (already a silent-acceptance smell — coordinate with
  cfdb-lens).

- **Decision 5 (cfdb invariants):** Anti-drift-relevant additions to
  cfdb-lens's set:
  - Ban any new field named `repo_url` outside `project.rs`'s renamed
    `repo_clone_url` migration path.
  - Ban any new struct field literal named `target` (without `_repo`
    suffix) in `orchestrator-types` or `orchestrator-runtime` — too
    ambiguous, would silently alias to the routing key.
  - Ban any new spec heading in `specs/concepts/*.md` that uses
    `routing_target`, `routing_key`, `repo_slug`, `target_slug`,
    `project_repo`, `workspace_repo`, `forge_repo`, or `tenant` for
    the routing-key concept (graph-specs catches this if the spec
    declares a `pub` type with that name; an explicit cfdb name-pattern
    rule is belt-and-braces).
  - Ban any new identifier matching the regex `r"\btenant(_id)?\b"` in
    `crates/` or `specs/`. Tenant terminology never made it past the
    PROPOSAL doc; do not let it leak into code.

### Spec corpus drift — what to do with the ~7 existing concept docs

The seven existing docs that mention `target_repo`
(`agent_contract.md`, `brief_contract.md`, `configuration.md`,
`intake_validation.md`, `preflight_criterion.md`, `profile.md`,
`registry.md`) all use it correctly today — they reference it as the
routing key. After `target_repo.md` lands:

- **No prose changes needed in the seven existing docs.** They already
  use the canonical name. Each gains a `- depends on: target_repo`
  edge bullet in a follow-up sweep brief — a graph-specs concern, not
  a renaming concern.

- **`registry.md:163-168` (the transitional clause)** is unchanged:
  briefs without a project still fall back to
  `brief.payload.target_repo`. The clause now references the
  canonical-typed `target_repo` rather than a bare JSON string field.

- **`profile.md`** uses `target_repo` 8 times correctly; it remains
  the per-target_repo profile fetch site.

This means the spec drift cost of landing `target_repo.md` is
near-zero on the prose side and limited to graph-specs edge bullets in
a sweep brief. Important: the same brief that lands `target_repo.md`
should rename `Project.repo_url → Project.repo_clone_url` AND update
`registry.md`'s declaration of `Project` to match — that single
change keeps the spec corpus coherent. Other spec edits go in a
follow-up sweep.

## §3 — Non-negotiables

1. **The canonical name is `target_repo`.** Not `routing_target`, not
   `repo`, not `target`, not `repo_slug`. Anti-drift hard line.
   **CONTESTED** — ddd-lens may argue for a fresher / more semantic
   name on ubiquitous-language grounds; per target.md §6, anti-drift
   wins on naming.

2. **`Project.repo_url` is renamed to `Project.repo_clone_url`** in a
   follow-up brief that lands alongside (or immediately after)
   `target_repo.md`. Without this rename, the codebase keeps two
   semantically-overlapping names (the typed `repo_url` and the
   canonical `target_repo`) competing for the same concept.
   **CONTESTED** — agentry-expert may resist breaking serialized
   `Project` records; the rename has a one-cycle migration cost
   (serde alias for one release).

3. **`Brief.target_repo` (typed) replaces `Brief.payload.target_repo`
   (untyped JSON) over time, NOT in one shot.** No big-bang. No
   wire-format break. No risk of invalidating in-flight briefs.
   The parallel typed accessor + cfdb-banned new untyped reads is
   the only acceptable migration shape. **CONTESTED** — clean-arch
   may want a faster migration; per CLAUDE.md §1, no-break-glass
   wins.

4. **Forge prefixing is NOT part of the canonical `target_repo` form.**
   `target_repo` is `owner/repo`, never `forge:owner/repo`. The
   forge-prefixed shorthand stays bound to `Project.forges` (a
   project's enumeration of known forges) and is resolved separately
   via `ForgeConfig.default_host`. **CONTESTED** — security/permit-lens
   may want forge encoded in the routing key for blast-radius reasons;
   I argue the forge is resolved deterministically from project +
   config, not encoded in the per-brief field.

5. **`tenant` and `tenant_id` are forbidden in new code and specs.**
   Cfdb ban rule on the bare regex. Anti-drift hard line — the term
   only ever appeared in narrative aspiration docs and would split
   the vocabulary if reintroduced. **NOT CONTESTED.**

6. **`target_repo.md` includes the exhaustive `<!-- aliases: ... -->`
   block at the top of the file**, BEFORE the first `##` heading, per
   RFC-034 v3.3. Every name surveyed (including ones rejected as
   not-actually-the-same-concept like `Project`, `forges`, `tenant`)
   appears in that block with a one-line explanation. **NOT
   CONTESTED** — graph-specs-expert and cfdb-expert both depend on
   this block for their downstream invariants.

7. **No new spec heading anywhere in `specs/concepts/*.md` uses the
   rejected candidates as a `pub`-type name** (`routing_target`,
   `routing_key`, `repo_slug`, `target_slug`, `workspace_repo`,
   `project_repo`, `forge_repo`, `tenant`, `tenant_id`).
   graph-specs's heading-vs-`pub`-type bidirectional check enforces
   this for free if no Rust file declares one of these — but the
   anti-drift discipline is to NEVER ADD ONE. **NOT CONTESTED.**

8. **Operator-facing prose stays consistent.** `CLAUDE.md`,
   `docs/dogfood-protocol.md`, `docs/captain-doctrine.md`,
   `docs/substrate-isolation-and-profile.md`, the captain CLI's `--help`
   text, and the dashboard's column headers all use `target_repo` as
   the literal string. No prose rewrites needed today (they already do)
   — the non-negotiable is that no future spec/brief reframes them.
   **NOT CONTESTED.**

---

**CONTESTED count: 4** (items 1, 2, 3, 4). Below the ≥3 threshold's
strict re-framing trigger interpretation only because items 5–8 are
uncontested anchor points. Per target.md §6, anti-drift's lens position
on naming (item 1) is the one synthesis must defer to if disagreement
appears.
