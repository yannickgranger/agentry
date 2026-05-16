# cfdb-expert lens verdict — target_repo

## §1 — Archaeology (cfdb view)

### What the extractor actually emits

From the three landed rules I can confirm the cfdb extractor surfaces:

- `:Item` nodes with `qname`, `crate`, `file`, `line`, `is_test`. Used for
  declaration-shape bans (`arch-ban-inline-cfg-test-in-src.cypher`).
- `:CallSite` nodes with `callee_path` (the textual callee identifier the
  author wrote — bare method name for `foo.bar()`, fully-qualified for
  `std::process::exit(...)`), `is_test`, `file`, `line`.
- `[:INVOKES_AT]` edges from a caller `:Item` to a `:CallSite`.
- `caller.qname` regex matching to scope-exempt binary `main` functions
  (`arch-ban-process-exit-outside-bin.cypher`).
- `i.file` regex matching against path strings — but with a documented
  fragility: cfdb path normalization differs across environments
  (workspace-relative on host vs `/workspace/...` absolute in CI). The
  inline-cfg-test rule pads with `.*/` and the unwrap rule deliberately
  uses no path filter at all.

What the extractor does NOT (yet) surface as queryable facts, based on
the rules that exist and the patterns rejected from them:

- **String-literal contents inside expressions.** No `:Literal` node, no
  `expression.text` property. A rule cannot say "this `format!` macro's
  first argument matches `https://.*api/v1/repos/.*`".
- **Macro-internal AST.** `format!`, `serde_json::json!`, `vec!` expand
  before extraction; their string args are not first-class facts.
- **Field-name access on JSON values.** `payload.get("target_repo")` is a
  method call where `"target_repo"` is a string literal *argument* — the
  extractor sees the call to `get`, not the literal value of the arg, so
  a rule cannot key on "called `get` with `"target_repo"` as the arg".
- **Type-of-receiver discrimination.** `caller.is_test` exists, but
  there is no `cs.receiver_type = 'serde_json::Value'`. The unwrap rule
  works precisely because `unwrap` is a name-uniquely-bad — the rule
  cannot ask "unwrap of an `Option` returned from JSON parsing".

### Surface that target_repo bans must cover

From the file:line evidence (target.md §2 + my own grep run):

**Production reads of `payload.get("target_repo")`** (production scope —
`#[cfg(test)] = false`):

- `crates/orchestrator-runtime/src/intake_validation.rs:53` — `_unknown` fallback
- `crates/orchestrator-runtime/src/daemon.rs:186` — `_unknown` fallback at intake
- `crates/orchestrator-runtime/src/daemon.rs:958` — verifier dispatch propagation
- `crates/orchestrator-runtime/src/daemon.rs:978` — verifier dispatch insert
- `crates/orchestrator-runtime/src/daemon.rs:1362` — forge URL builder helper
- `crates/orchestrator-runtime/src/daemon.rs:1405` — `fetch_brief_profile`
- `crates/orchestrator-runtime/src/bin/captain.rs:229` — captain dispatch
- `crates/orchestrator-runtime/src/bin/captain.rs:426` — captain dispatch (second site)
- `crates/agentry-role-runtime/src/bin/auditor_claude_runner.rs:768,801,828`
- `crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs:471`
- `crates/agentry-role-runtime/src/bin/pr_rebaser_runner.rs:110`
- `crates/agentry-role-runtime/src/bin/preflight_criterion_runner.rs:116`
- `crates/agentry-role-runtime/src/planner.rs:244`

That is **at least 13 production sites today**. A blanket ban on
`payload.get("target_repo")` lands at ≥13 violations on the current
tree. **It cannot be the first rule.**

**URL builders that consume `target_repo` directly into a URL** (4 sites,
all production):

- `crates/orchestrator-runtime/src/redis_io.rs:406` — canonical (already
  inside `fetch_profile`, the layer we'd want to keep)
- `crates/coder-precommit/src/git_operator.rs:238`
- `crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs:140,142,217`
- `crates/agentry-role-runtime/src/bin/shipper_runner.rs:307`

**Hardcoded `"yg/agentry"` literals**: 0 in production `src/*.rs` outside
`#[cfg(test)]` scopes — the production sites read it dynamically from
brief payload. The literal appears overwhelmingly in `tests/` and
`src/bin/*_runner.rs` `Default` paths (e.g. `auditor_claude_runner.rs:768`).
A literal-string ban is a non-starter even if the extractor exposed
literal text — the surface is genuinely test-bound today.

### Why path-regex bans alone fail

Two sites need to be exempt from the eventual `payload.get("target_repo")`
ban: the canonical typed-accessor module (TBD by Decision 3), and the
existing `intake_validation` / `anchor_resolver` shims that the migration
explicitly preserves. The process-exit rule precedent (target.md §2 last
para) is to filter by `caller.qname` regex, not `cs.file` regex, because
path normalization is fragile. The cfdb-expert position: every
target_repo ban must scope its exemption by `caller.qname =~ '<crate>::<module>::.*'`,
not by `cs.file =~ '.*src/target_repo\\.rs'`.

## §2 — Proposed spec contribution

### Recommendation on Decision 4 (migration policy) — read first, since invariants depend on it

**Adopt "Parallel typed accessor" (Option B in target.md §3 Decision 4).**

The big-bang migration is ruled out by CLAUDE.md no-break-glass.
"Wrap, deprecate, sweep" puts the ban-rule at the *end* of the migration
chain — meaning the one structural fence we have is the last brake to
come on. The parallel-accessor path lands a typed surface immediately
(`Brief::target_repo() -> Option<&TargetRepo>`) and the cfdb ban can
then land **per call-site cluster** as each cluster is migrated. Each
new ban file is its own PR with zero-on-clean discipline preserved.

This is the migration ordering the cfdb-expert lens requires. Without
it, no ban rule below can be the first ban.

### Recommendation on Decision 5 — the invariant set

The framing's original list (every BriefDispatched has non-null
target_repo, etc.) was written before the archaeology. After the
archaeology, the cfdb-realisable set is **smaller and more layered**.
Reordered by landing sequence (first ban first):

#### Rule R1 — `arch-ban-target-repo-payload-get-outside-accessor.cypher`

The structural ban. Lands AFTER the typed accessor brief (i.e. after
`Brief::target_repo()` exists and intake_validation + anchor_resolver
have been migrated to use it). At that point every remaining
`payload.get("target_repo")` is a violation.

```cypher
// arch-ban-target-repo-payload-get-outside-accessor.cypher — bans direct
// JSON-payload reads of the routing key outside the canonical typed
// accessor on Brief.
//
// Rationale: target_repo is the routing key, the cfdb keyspace key, the
// credential-scope key, and the workspace-mount target. Bare JSON reads
// scatter parsing and slug derivation across modules and produce the
// three-shapes split-brain documented in council/target_repo/target.md
// §2. The single source of truth is `Brief::target_repo()`; every other
// read is split-brain risk.
//
// The cfdb extractor emits a CallSite per `.get()` invocation. We cannot
// key on the literal string argument "target_repo" because the extractor
// does not surface call-arg literal text. Instead we ban every call to
// `get` from production scope outside the canonical accessor module.
// This is intentionally broader than "get of "target_repo"" — the ban
// reads "no JSON-shape pokes from prod outside the accessor"; the
// accessor module is the only place that touches `serde_json::Value`
// for routing-key fields.
//
// Filters:
// - cs.callee_path = 'get' — restricts to the bare method-name form
//   used on serde_json::Value. (Map::get and HashMap::get also match;
//   they are equally banned outside the accessor — those types should
//   not be read from brief payload either, in the canonical model.)
// - caller.is_test = false AND cs.is_test = false — exempt test scopes.
// - NOT caller.qname =~ 'orchestrator_types::brief::.*' — exempt the
//   canonical accessor module that owns Brief and target_repo lookup.
// - NOT caller.qname =~ 'orchestrator_types::target_repo::.*' — exempt
//   the typed-accessor module if it lives in its own file (Decision 3).
//
// Exemptions are by `caller.qname` not `cs.file` — cfdb path
// normalization differs across environments (council/target_repo/target.md
// §2 confirms the same fragility caught by the process-exit rule).
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   intake_validation.rs:53, daemon.rs:186, daemon.rs:958,
//   daemon.rs:978, daemon.rs:1362, daemon.rs:1405,
//   captain.rs:229, captain.rs:426,
//   auditor_claude_runner.rs:768/801/828,
//   ci_watcher_runner.rs:471, pr_rebaser_runner.rs:110,
//   preflight_criterion_runner.rs:116, planner.rs:244.
//
// Estimated current-tree violation count: ≥13 (production sites only).
// LANDABLE only after migration brief that converts all 13 to the
// typed accessor. Until then, this rule MUST NOT be added to .cfdb/queries/.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path = 'get'
  AND caller.is_test = false
  AND cs.is_test = false
  AND NOT caller.qname =~ 'orchestrator_types::brief::.*'
  AND NOT caller.qname =~ 'orchestrator_types::target_repo::.*'
RETURN caller.qname, caller.crate, cs.file, cs.line
```

**Honesty disclosure on R1:** this ban catches *all* `.get(...)` calls
in production outside the accessor module, not just `payload.get("target_repo")`.
That is broader than the prose suggests. I am proposing it deliberately
because the extractor cannot key on call-arg literals — and the accepted
collateral is "production code does not reach into `serde_json::Value`
or `HashMap` at all outside of well-typed accessor modules". Other
lenses (especially `clean-arch`) should view this as a feature, not a
bug, but it is **CONTESTED** because it broadens scope beyond the
council's narrow target. If consensus rejects the broader scope, R1 is
not landable as-is and must be deferred until the cfdb extractor adds
call-arg literal facts.

#### Rule R2 — `arch-ban-target-repo-slug-derivation-outside-accessor.cypher`

```cypher
// arch-ban-target-repo-slug-derivation-outside-accessor.cypher — bans
// callers of sanitize_target_repo_slug and parse_target_repo from outside
// the canonical accessor + the existing two helper modules.
//
// Rationale: slug derivation and owner/repo splitting are operations on
// the routing key that must travel with the type, not be re-invoked
// from arbitrary call sites. Today there are three callers
// (intake_validation, anchor_resolver, redis_io); tomorrow that should
// be two (the type itself + a thin compat shim).
//
// The two functions are uniquely-named in the agentry crates (verified by
// grep — see council archaeology), so a callee_path equality match is
// safe.
//
// Pre-landing fix list: none required if the typed accessor brief moves
// these calls into the type's own impl. If callers remain elsewhere the
// rule lands at >0 and is rejected.
//
// Estimated current-tree violation count: 0 if the typed-accessor brief
// also moves the helper calls into orchestrator_types; otherwise 2-3.
// LANDABLE in the same brief that introduces the typed accessor.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE (cs.callee_path = 'sanitize_target_repo_slug'
    OR cs.callee_path = 'parse_target_repo')
  AND caller.is_test = false
  AND cs.is_test = false
  AND NOT caller.qname =~ 'orchestrator_types::target_repo::.*'
  AND NOT caller.qname =~ 'orchestrator_types::brief::.*'
RETURN caller.qname, caller.crate, cs.file, cs.line, cs.callee_path
```

#### Rule R3 — `arch-ban-cfdb-keyspace-derivation-outside-accessor.cypher`

The slug is also the cfdb keyspace name (anchor_resolver.rs:33-34 and
intake_validation.rs:148). If an unrelated caller computes a keyspace
name from a string, the per-target_repo isolation guarantee leaks.

```cypher
// arch-ban-cfdb-keyspace-derivation-outside-accessor.cypher — bans
// inline construction of cfdb keyspace path components from outside the
// canonical TargetRepo type.
//
// Rationale: the cfdb keyspace name MUST be derived from the routing
// key by exactly one function. Multiple derivations diverge on edge
// cases (empty slug, leading underscore, unicode) and produce
// silently-mismatched keyspaces — the worst possible failure mode for
// a per-target isolation key.
//
// Realistic ceiling: this rule cannot directly enforce "no inline
// derivation" because the extractor does not see string-format-arg
// literals like format!("/var/lib/agentry/cfdb/{slug}", slug = ...).
// What it CAN enforce is "no caller of PathBuf::from in this domain
// outside the typed module", which is too broad. Therefore this rule
// is REJECTED AS-IS by cfdb-expert and replaced by an operational
// invariant in the spec: "All cfdb keyspace path derivation goes
// through TargetRepo::cfdb_keyspace()". Future cfdb extractor extension
// (call-arg literal facts) will let this become a real ban.

// (No query body — this rule is a placeholder showing what was
// considered and rejected. Do not add this file to .cfdb/queries/.)
```

#### Rule R4 — `arch-ban-forge-api-url-outside-builder.cypher`

```cypher
// arch-ban-forge-api-url-outside-builder.cypher — bans inline
// reqwest::Client::get / post calls from production code outside the
// canonical forge URL builder module.
//
// Rationale: every scattered `format!("https://{forge_host}/api/v1/repos/{owner}/{repo}/...")`
// is an opportunity for routing-key drift (stale slug shape, wrong
// forge host resolution, missing token header). The canonical
// fetch_profile / fetch_profile_url pair in redis_io.rs is the
// reference; ci_watcher_runner.rs:140/142/217 and shipper_runner.rs:307
// each re-invent the URL. A type-level fix moves URL construction onto
// TargetRepo::forge_url(forge_host, path), and this rule bans the
// "naked reqwest::get/post" pattern outside the builder module.
//
// The extractor surfaces fully-qualified callee paths for path-form
// calls (process-exit precedent), which means
// `reqwest::Client::get` / `reqwest::Client::post` resolve as the
// callee_path. Method-form calls (`client.get(url)`) surface only as
// 'get' / 'post' callee — too generic to ban. This rule therefore
// catches only the explicit-path form, which is rare in agentry and
// not the actual offender.
//
// Conclusion: this rule is REJECTED AS-IS by cfdb-expert. A real ban
// would need either (a) a string-literal fact extractor extension, or
// (b) a wrapper-type rule that bans constructing a `reqwest::Client`
// outside the URL builder module. Option (b) is feasible but expensive
// — it requires `Client::new` and `Client::builder` to be called only
// from one module, which is a layering decision out of scope for the
// target_repo council. Recommend logging this as a follow-up cfdb
// extractor RFE rather than a same-brief ban.

// (No query body — this rule is a placeholder. Do not add this file to
// .cfdb/queries/.)
```

#### Net cfdb invariant set (proposed for the spec)

**Landable in the same brief as the typed accessor:** R2.
**Landable in a follow-up brief that completes the migration:** R1
(with the contested-broader-scope caveat).
**Not landable today; recorded as operational invariants instead:** R3, R4.

### Spec-fragment contribution (`#### Operational invariants` section)

These prose invariants map 1:1 to the rules above and **must appear in
`specs/concepts/target_repo.md`** under `#### Operational invariants
(not enforced by graph-specs)`:

- The routing key is read from a brief through exactly one accessor on
  `Brief`. Direct `Brief::payload` JSON pokes for `target_repo` are
  forbidden in production code; `arch-ban-target-repo-payload-get-outside-accessor.cypher`
  enforces this once the accessor migration is complete (see Migration §).
- Slug derivation (the filesystem- and keyspace-safe form of the
  routing key) is performed by exactly one function, owned by the
  `TargetRepo` type. `arch-ban-target-repo-slug-derivation-outside-accessor.cypher`
  enforces this on landing of the typed accessor.
- The cfdb keyspace name for a target_repo is derived by exactly one
  function on `TargetRepo`. (Not currently structurally enforceable —
  the cfdb extractor does not surface format-arg literals; tracked as
  operational invariant pending extractor extension.)
- The forge API URL for a target_repo is constructed by exactly one
  builder on `TargetRepo`. (Same extractor limitation; same operational
  fallback.)
- The `_unknown` fallback in `intake_validation.rs:55` is **terminal
  behaviour during migration only** — once `Brief::target_repo()`
  exists, intake REJECTs missing routing-key briefs at the daemon
  boundary. The fallback string is removed in the same brief that
  lands R1.

### Spec-fragment contribution (heading-level concepts)

The cfdb lens needs the following `##` headings to exist in
`specs/concepts/target_repo.md` so the eventual ban-rule comments can
cite them by heading-name (this is a hook for graph-specs cross-spec
references, not enforced today but lossless to ship):

```markdown
## TargetRepo
## TargetRepoParseError
```

Cross-cutting `## TargetRepo` is the canonical type. `##
TargetRepoParseError` is the typed parse error so callers do not
re-discover the validation rules (`owner.is_empty()`, `repo.contains('/')`
etc.) inline as `redis_io.rs:457-467` does today.

### Recommendation on Decisions 1, 2, 3 (where cfdb has skin in the game)

- **Decision 1 (canonical shape) — Option C (both)**, with the cfdb
  caveat that the **only ban-able vocabulary** is "string-shaped routing
  key on Brief". The `Project` envelope is a separate concept the cfdb
  rules above do not touch. C is fine; A is also fine; B is the only
  one cfdb-expert objects to (because it tries to ban a payload field
  whose ban-rule landing requires the typed type to exist anyway —
  circular).

- **Decision 2 (value content) — Shorthand `owner/repo`**, exactly the
  current dominant shape. Forge prefix lives separately (matches
  `Project.forges`). Adopting forge-qualified or structured `{forge,
  owner, repo}` would require migrating every test fixture
  (`"yg/agentry"` literals everywhere) and expanding the cfdb ban
  surface to the forge prefix vocabulary. Not landable in one brief.

- **Decision 3 (type location) — `orchestrator-types/src/target_repo.rs`
  (its own module)**. The cfdb ban rules above all use
  `caller.qname =~ 'orchestrator_types::target_repo::.*'` as the
  exemption pattern. Co-locating with `Brief` (`brief.rs`) means the
  exemption regex would be `orchestrator_types::brief::.*` which is
  too broad — it would exempt every accessor on Brief, not just the
  routing-key one. Standalone module is the cleanest exemption shape.

### Recommendation on Decision 6 (naming)

Pick `target_repo` (matches existing usage). cfdb-expert does NOT
propose any naming-ban rule. The naming-ban surface (banning `repo_url`
or `forges` or `clone_url` as homonyms) is unrealisable today: those
are valid names for *different* concepts (`repo_url` is full URL,
`forges` is a Vec, `clone_url` is a derived value). Banning a name
without banning the concept is a process rule, not a structural one,
and CLAUDE.md prefers structural fences.

### Pre-rejection list (invariants other lenses may propose; cfdb cannot enforce)

The cfdb-expert lens calls these out *before* synthesis to save round
trips. Each has a sharper alternative.

1. **"Every BriefDispatched event has non-null target_repo"** — proposed
   in target.md §3 Decision 5 candidate list. **Cannot be enforced by
   cfdb** because cfdb extracts compile-time facts (Item, CallSite),
   not runtime event payloads. Sharper alternative: enforce at the
   *compile-time type*: `Brief::target_repo()` returns a non-Option
   typed value once migration is complete; the type system enforces
   non-null. The ban shape becomes "no `Option<TargetRepo>` field on
   BriefDispatched event" — structural.

2. **"target_repo matches a registered topology"** — proposed in
   target.md §3 Decision 5. **Cannot be enforced by cfdb** because
   topology registration is runtime state in Redis, not a code fact.
   Sharper alternative: the validator function lives in one place
   (`orchestrator_types::topology::TopologyRegistry::resolve(&TargetRepo)`)
   and a cfdb rule bans alternative resolvers — but this requires the
   resolver to be a uniquely-named method, and at landing time there
   is no such resolver. Defer until topology council runs.

3. **"Every brief references its target_repo by ProjectSlug, not bare
   string"** — likely from domain-modeler. **Cannot be enforced by
   cfdb** because the extractor cannot distinguish a `project: Some("foo")`
   brief from a brief whose payload happens to carry `target_repo: "foo"`
   — both are `String` at the type level. Sharper alternative: make
   `Brief::project: Option<ProjectSlug>` (newtype) and `Brief::target_repo()`
   route through the project resolver if `project.is_some()`. This is
   a type-system fix, not a cfdb ban; cfdb-expert will not propose a
   `.cypher` for it.

4. **"No string literal matching `^[a-z0-9-]+/[a-z0-9-_]+$` outside test
   fixtures"** — proposed in target.md §3 Decision 5 candidate list.
   **Cannot be enforced by cfdb** today: the extractor does not surface
   string-literal contents as facts. Sharper alternative: defer until
   the extractor gains a `:Literal` node type with a `text` property;
   record as an operational invariant in the spec until then. Do NOT
   propose a regex-on-source-text shell-script gate as a substitute —
   that is process, not structure, and conflicts with the project's
   fence-first discipline.

5. **"Every adapter that constructs a forge URL must use the typed
   builder"** — likely from clean-arch. Same extractor limitation as
   #4 (the URL is a `format!` string, not a typed call). Sharper
   alternative: make `reqwest::Client` private to a single
   `forge_client` module, and ban `reqwest::Client::new` /
   `reqwest::Client::builder` callers outside that module via cfdb
   `cs.callee_path = 'reqwest::Client::new'`. That is realisable, but
   it is a separate ban that belongs to a forge-client council, not
   target_repo. Defer.

6. **"target_repo as credential-scope key — no permit may name a
   target_repo not on the brief"** — likely from
   security/multi-tenant-permit. cfdb cannot reason about runtime
   permit-scope coupling. Sharper alternative: type-system — the
   permit broker takes `&TargetRepo` from the typed accessor, never
   from a separate string. cfdb can ban "permit broker module imports
   anything from `serde_json`" via an `Item` query on imports if the
   extractor surfaces `:Use` nodes — needs verification.

## §3 — Non-negotiables

1. **Every cfdb invariant the spec lists must map to a complete,
   parseable `MATCH ... RETURN` Cypher query, with a comment header
   matching the existing rule style, AND must return zero rows on the
   day it lands.** No rule that catches >0 violations on the day of
   the brief that lands it. No baseline file. No allowlist. No
   ratchet. (Per CLAUDE.md ban-rule discipline; non-negotiable in all
   contexts.)

2. **Migration policy is "parallel typed accessor" (Option B in target.md
   Decision 4).** Big-bang is ruled out by no-break-glass; "wrap,
   deprecate, sweep" puts the structural fence at the end of the
   migration which loses the fence's value. Parallel-accessor lets R2
   land with the typed accessor and R1 land in a follow-up sweep.
   `CONTESTED` — agentry-expert may want a different verb sequence in
   the dogfood brief skeleton; cfdb-expert insists on this ordering
   because it is the only one that lets a ban land at zero on the
   first try.

3. **Exemptions in cfdb rules are scoped by `caller.qname` regex, never
   by `cs.file` regex.** Path normalization is fragile across
   environments (precedent: process-exit rule comment).

4. **The canonical type lives in its own module
   `orchestrator-types/src/target_repo.rs`.** Co-locating with `Brief`
   in `brief.rs` would force the exemption regex
   `orchestrator_types::brief::.*` which exempts every Brief accessor,
   not just the routing-key one. `CONTESTED` against domain-modeler if
   they want co-location.

5. **R1 (the broad "no `.get` outside accessor" ban) lands AFTER the
   migration brief that removes all 13+ production payload pokes, NOT
   in the same brief that introduces the type.** The introducing brief
   lands R2 only (which can hit zero on the first try once the helper
   functions move).

6. **The `_unknown` fallback at `intake_validation.rs:55` is removed in
   the same brief that lands R1, replaced with intake REJECT for missing
   target_repo.** `CONTESTED` against agentry-expert who may want a
   transitional WARN period — cfdb-expert position is that once R1
   lands, the fallback has no caller and must be deleted in the same
   PR (orphan code is split-brain seed).

7. **R3 (cfdb keyspace derivation ban) and R4 (forge URL builder ban)
   are NOT landable as cfdb rules today; they are operational
   invariants in the spec and should be lodged as cfdb-extractor RFEs
   (need string-literal fact extraction) for future structural
   enforcement.** This is non-negotiable: do not ship a "rule" that
   the extractor cannot really enforce — that is the metric-ratchet
   anti-pattern in disguise.

8. **The naming-ban surface is empty.** No cfdb rule will ban
   `repo_url`, `forges`, `clone_url`, or `project` as homonyms because
   each is a legitimately different concept. Naming discipline is the
   anti-drift lens's domain; cfdb declines to encode it.

**Contested item count: 4** (items 2, 4, 6, and the broader-scope
caveat on R1 in §2). Below the ≥3 re-framing threshold? No — at 4 it
*is* at the threshold. cfdb-expert flags this for synthesis attention.

Total cfdb rules proposed: **2 landable (R1, R2)** + **2 deferred as
operational invariants (R3, R4)** + **6 pre-rejected proposals from
other lenses with sharper alternatives**.
