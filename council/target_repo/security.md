---
status: draft
lens: security/multi-tenant-permit
---

# security/multi-tenant-permit lens verdict — target_repo

## §1 — Archaeology (security view)

`target_repo` is a routing-key, credential-scope-key, filesystem-path-key,
keyspace-key, and clone-URL-component all at once, but it enters the
system as `serde_json::Value::get("target_repo")` and is **never validated
at the trust boundary**. Validation is opportunistic, scattered, and
asymmetric across the four use sites — only `parse_target_repo` in
`redis_io.rs:457` actually rejects malformed input, and only on the
profile-fetch path. The other three use sites accept any string.

### G1 — Path traversal in slug → cfdb path / specs cache path

`sanitize_target_repo_slug` (`anchor_resolver.rs:50-61`) replaces `/` and
non-`[A-Za-z0-9_]` characters with `_`. This is byte-character mapping,
not normalization, and the documented post-condition is silent on the
following inputs:

- Empty string `""` — comment at `:48` says "returned as-is" but the
  resulting slug is empty. `db_path = req.work_root.join("cfdb").join("")`
  in `intake_validation.rs:92` collapses to `work_root/cfdb` itself, not
  a subdirectory. `marker_path = db_path.join(format!("{slug}.head_sha"))`
  becomes `work_root/cfdb/.head_sha` — a hidden file in the cache root.
  Any subsequent slug then writes a `<slug>.head_sha` sibling, but the
  empty-slug entry pollutes the parent.
- A single dot `"."` → `"_"` (safe). But `".."` → `"__"` (safe). However
  the **path concatenation** in `intake_validation.rs:92,93` and
  `anchor_resolver.rs:33` uses `PathBuf::join` directly on the
  unsanitized slug only AFTER the byte-replacement — there is no
  defense-in-depth `Path::components()` check rejecting
  `Component::ParentDir` like the one in
  `anchor_resolver.rs:178-184` for spec paths. Today the byte-map
  prevents `..` from surviving; the moment any future change introduces
  a "preserve dots in slug" exception (e.g. for a repo named `foo.bar`),
  the joined path acquires traversal capability with no fence.
- Unicode normalization: `is_ascii_alphanumeric` correctly rejects
  non-ASCII, but the slug is also reused as the cfdb keyspace
  (`anchor_resolver.rs:34`) and the JSON filename
  (`intake_validation.rs:186` → `db_path.join(format!("{slug}.json"))`).
  Two visually-distinct repos (e.g. `yg/agentry` vs. some hypothetical
  `yg-agentry`) collapse to different slugs deterministically — that's
  fine — but the slug is a one-way function: collisions are possible
  (`yg/foo` and `yg_foo` both map to `yg_foo`). Two distinct briefs can
  thus share a cfdb keyspace and a marker file, and one brief's
  extraction can satisfy the other's cache hit (`intake_validation.rs:95-99`)
  even though the source repos differ.

The **collision risk is not theoretical**: the marker file holds only
the head_sha string, with no record of which target_repo produced it. A
brief for `yg/foo` at sha `abc123` will be served from the cache when a
brief for `yg_foo` arrives at the same sha, and the resolved spec/cfdb
data will be from the wrong repo. In a multi-project Captain world this
is a cross-project data leak.

### G2 — `_unknown` fallback is a silent shared keyspace

`intake_validation.rs:55` and `daemon.rs:188` both do
`brief.payload.get("target_repo").and_then(|v| v.as_str()).unwrap_or("_unknown")`.
A brief without `target_repo` is **not rejected** — it is routed to the
shared `_unknown` keyspace.

Concrete consequences:

1. `daemon.rs:196-203` builds `clone_url` as
   `https://{forge_default_host}/_unknown.git` — a real `git clone`
   attempt against a literal repo named `_unknown` on the configured
   forge. If an operator ever creates a repo at that name (intentionally
   or as a honeypot), every malformed brief silently downloads its
   contents. The clone outcome is logged at WARN
   (`daemon.rs:225`) but **does not block intake** — the brief proceeds
   to permit minting and spawn.
2. `anchor_resolver.rs:33` builds
   `cfdb_db = /var/lib/agentry/cfdb/_unknown` and `cfdb_keyspace = "_unknown"`.
   Multiple briefs from different real targets that just happen to
   have stripped/missing `target_repo` fields all share one keyspace and
   one specs cache directory, and contract assertions resolve against
   whichever repo most recently extracted into it. This is a contract-
   integrity hole independent of the path-traversal one.
3. The framing's Decision 5 candidate "ban the `_unknown` fallback" is
   correct but understated — `_unknown` is not just a routing-loss bug,
   it is a remote-fetch-of-attacker-named-repo bug.

### G3 — Token interpolation into a partially-validated string

`daemon.rs:1470-1475` builds the bare-clone URL as:

```
"https://oauth2:{token}@{forge_host}/{target_repo}.git"
```

The `target_repo` substituted in is the raw `brief.payload.target_repo`
string. `parse_target_repo` is **not** called on this path —
`forge_url` is invoked elsewhere (see daemon worktree setup) without
the owner/repo sanity check that `parse_target_repo` performs.
Concretely-malicious target_repo values can:

- Inject URL fragments: a `target_repo` of
  `yg/agentry@evil.example.com/foo` produces
  `https://oauth2:TOKEN@forge.local/yg/agentry@evil.example.com/foo.git`,
  which `git clone` will treat as a userinfo-bearing URL pointing at
  `evil.example.com` — leaking the GITEA_TOKEN to a third party.
- Inject query strings or path components that bypass forge ACLs.
- Inject CRLF if it ever ends up in an HTTP header (none of the
  current call sites do, but the risk follows the value).

The `parse_target_repo` regex-equivalent (`split_once('/')` plus
non-empty + no nested `/` in repo) is too weak to defend against this:
it permits `@`, `.`, `:`, `?`, `#`, and any other URL-meaningful
character in either component. Whitelist enforcement (matching
`^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$` plus a no-leading-dot rule) is the
minimum bar; even then, the `.` allowance must be reviewed against
git-host treatment of dotted segments.

### G4 — Permit-scope is decoupled from target_repo

`seed.rs:31-49` derives `forge:write:<owner>/*` permits from
`cfg.forge.allowed_owners`. The expansion happens **at seed time**, once
per role. There is **no daemon-side check** that
`brief.payload.target_repo`'s owner is in `allowed_owners` before the
brief is admitted. The verification is deferred entirely to whatever
permit-broker code consumes `forge:write` scopes — which today is
prefix matching, not scoped to target_repo.

Concrete consequence: if `allowed_owners = ["yg"]` and a brief arrives
with `target_repo = "evil-org/payload"`, the daemon will:

1. Slug-extract under `cfdb/evil-org_payload/` (filesystem write).
2. Clone the repo (filesystem + network write, plus token leak per G3).
3. Mint a permit with `forge:write:yg/*` scope.
4. Spawn the container with `target_repo` in the startup bundle.

The forge-write itself fails at broker time (good), but **the
filesystem extraction, the spec cache, the network egress, and the
container spawn all complete**. The blast radius is everything the
spawned role can do that doesn't require `forge:write` — including
reading every cached secret bind-mounted (per `secrets.md` rows 1, 4),
emitting tracing with the leaked clone-URL, and writing to the per-
brief workspace. If permit-broker prefix matching ever has a bug
(e.g. treating `forge:write:yg/*` as matching `yg-evil/repo` because
the `/` is not anchored), the write goes through too.

The framing's Decision 5 invariant set is silent on this; it must be
explicit: **target_repo's owner must be intersected with
allowed_owners at intake**, not deferred to permit-broker post-mint.

### G5 — Implicit forge binding (Shape A) is a change-default attack surface

Today's Shape A `target_repo = "yg/agentry"` carries no forge identity.
The forge is resolved at clone-URL-construction time via
`cfg.forge.default_host` (`daemon.rs:201` falls back to
`"agency.lab:3000"` if unset). This means:

1. Every brief authored before a `default_host` change is silently
   rebound to the new forge. Briefs persisted in Redis or replayed
   from history don't carry their original forge.
2. If `default_host` is ever set per-process via env var
   (`AGENTRY_FORGE__DEFAULT_HOST`), the same `target_repo` string
   resolves to different forges in different daemon instances. The
   permit-scope (`forge:write:yg/*`) carries no forge prefix either,
   so the same permit applies to `yg/agentry` on `agency.lab` AND
   `yg/agentry` on `github.com` — different repos, same scope.
3. Shape C (`agency:yg/qbot-core`) per `Project.forges` in
   `project.rs:46-47` is forge-explicit. The security-correct choice
   is to migrate toward Shape C and freeze Shape A behind a deprecation
   shim that requires explicit `forge:` prefix or explicit
   `default_host` agreement.

### G6 — Validation locus is wrong (no early-rejection gate)

The earliest validation today is `parse_target_repo` in `redis_io.rs:457`,
which is invoked only on the profile-fetch path
(`fetch_profile` at `:404`). The slug-derivation path
(`sanitize_target_repo_slug`), the clone-URL-derivation path
(`forge_url`, daemon clone block), and the keyspace-derivation path
(`ResolverContext::for_target_repo`) all accept the raw string with no
parse-or-reject gate.

The correct locus is the **typed accessor** at the orchestrator-types
boundary, with an unconditional parse at brief-intake (`daemon.rs`
intake handler before any of `ensure_target_extracted`, `forge_url`, or
`fetch_profile` is called). A `Brief::target_repo() -> Option<&TargetRepo>`
that lazily parses but caches is exactly the Shape-Decision-1 Option C
mechanism the framing already lists; from a security view, it is
mandatory, not optional. Defense in depth requires every USE site to
also accept only `&TargetRepo`, never `&str`, so a future code path
cannot accidentally bypass the parse.

### G7 — Migration window introduces a parallel-accessor loophole

The framing's Decision 4 "parallel typed accessor" plan (introduce
`Brief::target_repo()` while leaving `payload.get("target_repo")` legal)
opens a loophole window: as long as both accessors exist, an attacker
who controls brief authoring can craft a payload where
`brief.payload.target_repo` is one value (parses cleanly via the typed
accessor) and a sibling field encodes a different value that some
legacy reader picks up. The mitigation is a cfdb ban that fires on
**any** `payload.get("target_repo")` outside the typed-accessor
implementation module, landing in the same brief that introduces the
typed accessor — not later.

## §2 — Proposed spec contribution

### Concept headings and ownership

The `target_repo.md` spec MUST own the `TargetRepo` type as a `## TargetRepo`
heading and declare it the **only** vocabulary for the routing key
inside the Briefing context. It MUST cross into the Permits context
explicitly via a `## Context Mapping` section (see DDD lens for shape;
security view: this must be a **shared kernel** because the
target_repo's owner gates `forge:write` scope construction at intake,
not just at use). The `## Context Mapping` section MUST list:

- `TargetRepo` is owned by Briefing.
- `TargetRepoOwner` (a sub-component, possibly a typed accessor on
  `TargetRepo`) is shared into Permits as the gate on `forge:write:*`
  scope expansion.
- `ForgeId` (the forge prefix in Shape C) is owned by Configuration
  and referenced by Briefing — an ACL relation, not shared kernel.

### Mandatory invariants in `#### Operational invariants`

1. **Charset and shape (parse-time):** A `TargetRepo` value MUST
   parse as `<owner>/<repo>` where owner and repo each match
   `^[A-Za-z0-9._-]{1,64}$` and neither starts with `.` or `-`. The
   total length MUST NOT exceed 200 bytes. Any other input is rejected
   at intake with a hard `BriefRejected` event and never reaches the
   slug derivation, clone-URL construction, or permit-mint pipelines.
2. **No `_unknown` fallback:** A brief whose payload lacks
   `target_repo` is rejected at intake. There is no shared keyspace,
   no fallback slug, no `_unknown` literal anywhere in source. The
   spec declares this as a hard invariant.
3. **Owner-allowlist intersection at intake:** The brief's
   `TargetRepo.owner()` MUST be present in
   `cfg.forge.allowed_owners` before intake admits the brief. A brief
   with an out-of-allowlist owner is rejected at intake and never
   reaches `ensure_target_extracted`, `forge_url`, or
   `fetch_profile`. This intersection is the pre-mint gate;
   permit-broker enforcement on `forge:write:<owner>/*` is
   defense-in-depth, not the primary check.
4. **Slug derivation is collision-free per (owner, repo) tuple:** The
   sanitization function MUST be injective over the allowed charset.
   If `_` is the replacement for any non-allowed character, then the
   allowed charset MUST exclude `_` from owner/repo (or the slug
   derivation must use a different separator). Collision detection at
   keyspace creation MUST reject re-use of an existing slug for a
   different `(owner, repo)` pair.
5. **No raw `target_repo` interpolation into URLs:** Clone-URL,
   forge-API-URL, and any other URL construction MUST take a
   `&TargetRepo`, never `&str`. The URL builder is the only function
   permitted to compose target_repo into a URL string. The cfdb ban
   in §3 enforces this structurally.
6. **Forge identity is explicit on the routing key, not derived from
   process default:** The canonical `TargetRepo` includes a
   `ForgeId`, either by parsing `forge:owner/repo` (Shape C) or by
   eager binding at brief-intake from `cfg.forge.default_host` (the
   bound value is captured into the brief envelope, not re-resolved at
   each use site). Two briefs with the same `owner/repo` text but
   different `ForgeId` are distinct routing keys; they get distinct
   slugs, distinct keyspaces, distinct permits.
7. **PermitScope expansion is parameterized by `TargetRepo` at mint
   time, not by `cfg.forge.allowed_owners` at seed time:** The
   `forge:write:<owner>/*` permit on a brief is derived from
   `brief.target_repo.owner()`, intersected with `allowed_owners`,
   rather than enumerating `allowed_owners` into N parallel scopes
   none of which may apply. (This is the multi-project precondition
   the framing flags in §1.)

### Recommendations on Decisions 1-6

- **Decision 1 (canonical shape):** Option C — typed `TargetRepo` is
  the routing key; `Project` is the policy envelope. Security
  rationale: a shared validation/parsing surface across both shapes is
  the only way to land invariant 1 above. Option B (canonicalize
  `repo_url`) is rejected because full URLs are harder to validate
  (full URL grammar is huge, and the forge identity is encoded
  positionally rather than typed).
- **Decision 2 (what does TargetRepo contain):** Structured
  `{ forge: ForgeId, owner, repo }`, parsed eagerly at intake from
  Shape C `forge:owner/repo` text. This eliminates G5. A bare
  `owner/repo` string at intake is bound to `cfg.forge.default_host`
  and the resulting `ForgeId` is captured into the typed value — never
  resolved again later.
- **Decision 3 (where the type lives):**
  `orchestrator-types/src/target_repo.rs`. Co-locating with `Project`
  invites a circular concept dependency (Project contains
  TargetRepo, but TargetRepo's permit-scope expansion depends on
  config which depends on neither). Co-locating with `Brief` ties
  TargetRepo's lifecycle to brief lifecycle in a way that prevents
  registry/topology code from referencing it cleanly.
- **Decision 4 (migration policy):** Parallel typed accessor with a
  same-PR cfdb ban on `payload.get("target_repo")` outside the
  accessor module. The accessor module is the **only** place
  `payload.get("target_repo")` is legal. All other call sites migrate
  to `Brief::target_repo() -> Result<&TargetRepo, RejectReason>` in a
  single sweep brief landing the typed accessor.
- **Decision 5 (cfdb invariants):** See §3.
- **Decision 6 (naming):** Keep `target_repo` as the canonical name —
  it matches existing brief payloads, dogfood-protocol verbs, and
  agent_contract docs. Rename `repo_url` and `forges[]` to either
  derive from `TargetRepo` or be eliminated. From a security view,
  the naming choice is secondary to invariants 1-7; the cfdb ban on
  the homonyms is what matters.

### `## Context Mapping` recommendation

```markdown
## Context Mapping

`TargetRepo` is owned by **Briefing**. It is consumed across two
boundaries:

- **Briefing → Permits (shared kernel on `TargetRepoOwner`):** the
  permit-mint code in Permits depends on the owner-component of every
  brief's `TargetRepo` to derive `forge:write:<owner>/*` scope. The
  shared-kernel relationship means a change to owner-component shape
  (e.g. introducing org/sub-org hierarchy) requires coordinated
  changes in both contexts.

- **Briefing → Configuration (anti-corruption layer):** the
  `ForgeId` component of `TargetRepo` is resolved at intake from
  `cfg.forge.default_host` (Shape A) or parsed inline (Shape C). The
  Configuration context's `ForgeConfig` is a Configuration concept;
  the resolution happens at the Briefing boundary so downstream
  consumers see only the resolved typed value.
```

## §3 — Non-negotiables

1. The `_unknown` fallback at `intake_validation.rs:55` and
   `daemon.rs:188` is **forbidden in source**. There is no acceptable
   degraded-mode fallback for missing `target_repo`. A brief without a
   parseable `target_repo` is rejected at intake. **Non-contested.**
   Even if existing self-host briefs are missing the field (they are
   not — `captain.rs:229` always sets it), the fix is to make captain's
   author-time check enforce the contract, not to keep the silent
   sink.
2. **CONTESTED — vs. agentry-expert:** The owner-allowlist
   intersection MUST happen at intake (daemon), before the clone, the
   slug derivation, or the permit mint. agentry-expert may argue that
   allowed_owners is a permit-broker concern and intake should be
   permissive. Security position: that gives a hostile or malformed
   brief a free filesystem write and a free clone before any gate
   fires. Defense in depth requires intake-time enforcement.
3. **CONTESTED — vs. anti-drift/naming:** The `TargetRepo` type MUST
   reject `_` in owner and repo (or use a non-`_` slug-replacement
   character) to make `sanitize_target_repo_slug` injective. Naming
   may want to keep `_` for compatibility with existing repo names;
   security position: collision-free slug derivation is a hard
   correctness invariant for cache and keyspace integrity.
4. The clone-URL builder (`daemon.rs:1470-1475`) MUST take a
   `&TargetRepo`, never `&str`. The `format!("...{target_repo}.git")`
   pattern is banned via cfdb ban-rule on string interpolation of any
   identifier named `target_repo`/`repo`/`clone_url` outside the
   designated URL-builder function. **Non-contested.**
5. **CONTESTED — vs. clean-arch:** The `TargetRepo` type carries a
   parse-time validation function and the permit-broker depends on
   `TargetRepo::owner()`. clean-arch may argue that a port-pure type
   should not embed validation logic. Security position: validation
   at the type boundary is the **only** way to make the invariants
   structural; deferring to a separate validator is exactly the
   scattered-validation anti-pattern that produced today's gaps.
6. **CONTESTED — vs. agentry-expert:** The migration MUST land the
   typed accessor AND the cfdb ban on
   `payload.get("target_repo")` outside the accessor module **in the
   same brief**. Splitting into "introduce accessor" then "ban
   loose access" leaves a multi-day window where both surfaces are
   live and a malicious or buggy brief can exploit the divergence.
   agentry-expert may want the split for brief-sizing reasons; from a
   security view this is the case where size-cost is justified.
7. The slug derivation MUST be either provably injective over the
   allowed charset, or accompanied by a runtime collision check that
   rejects keyspace re-use. Today the slug is a one-way hash from
   strings to strings with documented non-injectivity (`yg/foo` and
   `yg_foo` both → `yg_foo`). **Non-contested.**
8. **CONTESTED — vs. anti-drift/naming:** Forge identity MUST be
   present on every `TargetRepo` value at runtime, derived eagerly at
   intake. anti-drift may want a single shorter form. Security
   position: the implicit-default-forge binding is a change-default
   attack surface and the typed value must capture the bound
   `ForgeId` so two daemon instances with different `default_host`
   never produce equivalent permit-scope from equivalent
   `target_repo` strings.

### cfdb ban rules (security-relevant)

1. `arch-ban-payload-get-target-repo-outside-accessor.cypher` —
   `MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite) WHERE
   cs.callee_qname =~ ".*serde_json::Value::get" AND cs.literal_args
   =~ ".*target_repo.*" AND caller.qname !~
   ".*orchestrator_types::brief::target_repo_accessor.*" AND
   caller.is_test = false RETURN caller.qname, cs.line`. Zero rows on
   land day; landed in the same brief that introduces the typed
   accessor.
2. `arch-ban-target-repo-string-interpolation-in-url.cypher` —
   `MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite) WHERE
   cs.callee_qname =~ ".*format!|.*format$" AND cs.literal_args =~
   ".*\\\\{target_repo\\\\}.*" AND caller.qname !~
   ".*orchestrator_types::target_repo::url_builder.*" AND
   caller.is_test = false RETURN caller.qname, cs.line`. Zero rows on
   land day; existing `daemon.rs:1470-1475` migrates to the typed
   builder in the same brief.
3. `arch-ban-unknown-target-repo-fallback.cypher` —
   `MATCH (i:Item) WHERE i.kind = "fn_call_chain" AND i.text =~
   ".*get\\(\"target_repo\"\\).*unwrap_or\\(\"_unknown\"\\).*" AND
   i.is_test = false RETURN i.qname, i.file, i.line`. Zero rows on
   land day; `intake_validation.rs:55` and `daemon.rs:188` fixed in
   the same brief.

---

**Summary for team-lead:**
- Lens: security/multi-tenant-permit
- Verdict file: `/var/mnt/workspaces/agentry/council/target_repo/security.md`
- CONTESTED count: 4 (items 2, 3, 5, 6, 8 — five total CONTESTED
  markers across non-negotiables 1-8)
- Validation gaps found in current code:
  1. `sanitize_target_repo_slug` produces collisions on
     `_`-containing inputs (`anchor_resolver.rs:50-61`); marker file
     does not record source target_repo, enabling cross-target cache
     hits (`intake_validation.rs:95-99`).
  2. `_unknown` fallback silently reroutes missing-target_repo briefs
     to a shared keyspace AND attempts a real `git clone` of a
     literal `_unknown` repo (`intake_validation.rs:55`,
     `daemon.rs:188-203`).
  3. `forge_url` interpolates raw `target_repo` into a token-bearing
     URL with no whitelist enforcement (`daemon.rs:1470-1475`),
     allowing URL-fragment injection that leaks GITEA_TOKEN to
     attacker-controlled hosts.
  4. No daemon-side intersection of `target_repo.owner` with
     `cfg.forge.allowed_owners` before clone/extract/spawn — the
     allowlist is only enforced at permit-broker time on
     `forge:write` actions (`seed.rs:31-49` is seed-time only;
     daemon intake at `daemon.rs:175-230` does no owner check).
  5. Forge identity is implicit (`cfg.forge.default_host` resolution
     at use site), not bound at brief intake — same `target_repo`
     string can resolve to different forges across daemon instances
     (`daemon.rs:196-203`).
  6. Validation is asymmetric: `parse_target_repo` rejects malformed
     input only on the profile-fetch path (`redis_io.rs:457-467`);
     all other use sites accept the raw string.
  7. The migration plan as currently framed (Decision 4 "parallel
     typed accessor") opens a loophole window unless the cfdb ban
     lands in the same brief as the accessor.
