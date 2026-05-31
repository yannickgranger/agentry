# agentry-expert lens verdict — target_repo

## §1 — Archaeology (agentry runtime view)

### End-to-end flow of `target_repo` for a real recent brief

Trace target: `auto/brf_agentry_update_f4_captain_new_spec_v3` (commit
`fcf8935`, the F4 captain new-spec brief; `target_repo: "yg/agentry"` in
its payload, dispatched into `agentry-self-host-v0`).

**1. Authoring (captain CLI).** The `captain new-brief` subcommand at
`crates/orchestrator-runtime/src/bin/captain.rs:34-75` takes
`--target-repo <forge-shorthand>` as a clap String. At
`captain.rs:224-233` it inlines the value directly into the JSON payload
under the bare key `"target_repo"`:
```rust
let payload = json!({
    "target_repo": target_repo,
    "base_branch": base_branch.unwrap_or_else(|| DEFAULT_BASE_BRANCH.to_string()),
    ...
});
```
There is no validation, no parsing, no typed wrapper between the CLI arg
and the JSON value. `captain dispatch` later reads it back via the same
untyped `payload.get("target_repo").and_then(|v| v.as_str())` pattern at
`captain.rs:424-428` to print a one-line dispatch banner (`<unset>` is the
fallback, distinct from the `_unknown` fallback the daemon and resolver
use — already two divergent fallbacks for "missing routing key").

**2. Daemon intake (B6b path).** The daemon's `handle_brief` reads
`brief.payload.target_repo` four separate times:
- `daemon.rs:184-189` — for `ensure_target_extracted` slug derivation,
  fallback `"_unknown"`.
- `daemon.rs:1360-1364` — in `resolve_repo_for_brief` (legacy fallback
  when `brief.project` is None or the Project lacks `repo_url`), fallback
  `None`.
- `daemon.rs:1403-1407` — in `fetch_brief_profile`, fallback `""`.
- `daemon.rs:956-958` — when meta-event-cohort branch reads target_repo
  from a parent brief.

Each call site repeats the `.payload.get("target_repo").and_then(...)`
chain with a different fallback. There is no single accessor; the four
copies have already drifted on what "missing" means.

**3. Slug derivation (anchor resolver).** At
`anchor_resolver.rs:50-61`, `sanitize_target_repo_slug` replaces every
non-alphanumeric-underscore character with `_`. For `"yg/agentry"` it
returns `"yg_agentry"`. This slug is the cfdb keyspace name AND the
filesystem path component under `/var/lib/agentry/cfdb/` AND
`work_root/cfdb/<slug>/` AND `work_root/specs/<slug>/`. **It is the
single most security-load-bearing transformation of target_repo in the
runtime, and it lives in a `pub fn` taking `&str`** — so any caller can
sanitize anything as a "target_repo slug" without a typed contract.

**4. Forge URL construction.** Two sites build a token-free https URL:
- Daemon `daemon.rs:196-203` → `format!("https://{}/{}.git",
  forge_host, target_repo)` for `ensure_target_extracted`'s clone.
- Shipper helper `shipper_runner.rs:26-28` → `format!("https://{}/{}.git",
  forge_host, target_repo)` for `git push`/`git fetch`.

Both string-format. Both bypass `parse_target_repo` (the only validator
on the parse side, at `redis_io.rs:457-467`). Neither rejects
`target_repo: "../../etc/passwd"`. The Cypher injection guard in
`anchor_resolver.rs:88` (rejects qnames with `"`) has no equivalent here.

**5. Profile fetch.** `redis_io.rs:397-408` (`fetch_profile`) is the ONE
call site where target_repo is parsed before use:
`parse_target_repo(target_repo)?` returns `(&str, &str)` for `(owner,
repo)` — and validates that owner+repo are non-empty and repo contains
no `/`. This validator exists nowhere else in the runtime; the daemon's
own URL builders re-invent (badly) what `parse_target_repo` already does
in 11 lines.

**6. Per-brief workspace mount.** The bare clone at
`/var/mnt/workspaces/agentry-work/bare/<slug>.git` (where `<slug>` is
the `sanitize_target_repo_slug` output) is `git worktree add`'d into the
brief workspace. `RunAgentCtx.workspace.path` (spawner.rs:184) is then
bind-mounted into the role container as `/workspace`. `target_repo` itself
is NOT in `RunAgentCtx`; it travels separately, inside the startup
bundle JSON the daemon writes to the container's stdin.

**7. Role-runner ingestion.** Per the role-runner survey, only ONE
runner reads `target_repo` directly: `shipper-runner` at
`shipper_runner.rs:236-262` reads
`/brief/payload/target_repo` from the bundle with default
`"yg/agentry"`. The `coder-claude-runner`, `reviewer-claude-runner`,
`reviewer-mechanical-runner` all operate on `/workspace` (already
checked out at the right ref) and never need to know the routing key.
Other runners (`ci-watcher`, `pr-rebaser`, `auditor-claude`,
`planner`) also read `target_repo` from the bundle — `grep -rn
target_repo crates/agentry-role-runtime/src/bin/ | wc -l` yields 29
matches across 7+ binary files plus the `coder-precommit` crate.

**8. cfdb keyspace + extraction.** `ensure_target_extracted` at
`intake_validation.rs:90-188` clones the target_repo into a tempdir,
runs `cfdb extract --keyspace <slug>`, copies `specs/concepts/` into
`work_root/specs/<slug>/`. Marker file at `<slug>.head_sha` makes it
idempotent. **The slug derivation is the silent collision risk:**
`yg/agentry` and `yg-agentry` both sanitize to `yg_agentry`; nothing in
the runtime detects this. (Today there is one production target_repo so
it has not bitten; the council's job is to fence it before it does.)

### Where this lens disagrees with the framing's archaeology

- The framing lists three "shapes" (A bare slug, B repo_url, C
  forge-prefixed). I see a **fourth shape** in the wild: the
  `<slug>.git` URL constructed inline at two sites without going through
  Shape B. This is not a stored shape but a derived shape that
  participates in the same coupling problem.
- The framing's claim "every spec that mentions target_repo does so as
  a USE site" matches my reading. But several specs use FOUR DIFFERENT
  fallbacks for "missing target_repo": `"_unknown"` (intake_validation),
  `"yg/agentry"` (shipper_runner), `<unset>` (captain dispatch banner),
  empty string (fetch_brief_profile). Any spec we author MUST commit to
  one fallback semantic — the existing four-way drift is itself a
  bug-magnet.

## §2 — Proposed spec contribution

### Recommendations on Decisions 1-6

**Decision 1 — Canonical shape: Option C (both, with Project as
envelope, TargetRepo as routing-key newtype).** I rank Option B (Project
only) as runtime-infeasible: 7+ role runners + 4 daemon call sites read
`brief.payload.target_repo` directly today. Forcing them to thread a
project slug → Redis fetch → Project record → repo_url unwrap, in every
runner, in one cutover, breaks the dogfood team and the no-break-glass
rule kicks in. Option A (TargetRepo only) loses Project's policy
envelope (default_topology, base_branch, forges[]). Option C lets us
**add a typed accessor today, leave the JSON wire shape alone, and ban
new untyped readers in the same PR** — the only path the dogfood team
survives.

**Decision 4 — Migration policy: Parallel typed accessor, NOT
big-bang, NOT deprecate-and-sweep.** Brief sequence:

- **Brief 1 (this council's deliverable):** spec + the SAFE-NOW ban
  rules + the typed `Brief::target_repo()` accessor. The accessor lives
  on `orchestrator-types::Brief` and lazily parses the JSON payload —
  zero behavior change, no existing call site forced to migrate. The
  ban rules in this brief target ONLY new construction patterns that
  have no existing violations (see Decision 5).
- **Brief 2:** migrate the four daemon call sites
  (`daemon.rs:184,1360,1403,956`) to use the accessor.
- **Brief 3:** migrate the role runners (`shipper_runner.rs:238` and
  the 7+ other runners) to use a typed `bundle.target_repo()` helper on
  `agentry-role-runtime`.
- **Brief 4:** add the "ban payload.get(\"target_repo\") outside the
  accessor module" cfdb rule (which would have non-zero violations
  before brief 2+3 land — so per CLAUDE.md ban-rule discipline it ships
  in the same brief as the last cleanup, not before).

This is Option C of Decision 4 ("Wrap, deprecate, sweep") repackaged as
**wrap → migrate-1 → migrate-2 → fence** so each brief is single-context
and self-acceptance-passing, satisfying `feedback_brief_sizing` (no
brief touches >3 cascading files).

**Decision 5 — Invariants landable in brief 1.** Out of the framing's
candidates, these are zero-violation-on-develop-today and SHOULD ship in
brief 1:

1. *Ban inline `format!("https://{forge_host}/{target_repo}.git", ...)`
   outside the canonical URL builder.* TODAY there are 2 such sites
   (`daemon.rs:196`, `shipper_runner.rs:27`). Brief 1 introduces
   `clone_url_for(target_repo)` in `orchestrator-types`, migrates both
   sites in the same brief (3 files, 1 cascading change — fits the
   sizing rule), then the ban returns zero. **CONTESTED with
   ddd-lens** (which may want the URL builder somewhere else).
2. *Ban `payload.get("target_repo").and_then(|v| v.as_str()).unwrap_or(_)`
   anywhere outside `Brief::target_repo()`.* The accessor is added in
   the same brief, the four daemon call sites migrate to it.
   Pre-existing violations: 4. **MUST be migrated in brief 1**, not
   deferred — once the accessor exists, the call sites are in scope by
   the `discover` artifact and migrating them in brief 1 keeps brief 2
   clean.
3. *The `sanitize_target_repo_slug` helper MUST live in
   `orchestrator-types::TargetRepo::slug()` as the only canonical slug
   path.* Today it's a free `pub fn` in `anchor_resolver.rs:50` —
   trivially callable on any String. Brief 1 wraps it as a method on
   the newtype. Pre-existing call sites: 1 (daemon's
   `ensure_target_extracted` path, transitively). **MUST migrate in
   brief 1.**

These ban rules SHOULD NOT ship in brief 1 (they need the role-runner
migration in brief 3 first):

4. *Ban payload-direct reads in role-runner crates.* 7+ violations
   today. Defer to brief 4.
5. *Ban free-form regex-matching `^[a-z0-9-]+/[a-z0-9-_]+$` literal.*
   Speculative — no current evidence this pattern is being constructed.
   Defer until evidence accrues.

**Decision 6 — Naming: keep `target_repo`.** Renaming breaks JSON wire
compatibility on every existing brief in flight, every Redis-stored
brief replay, and the dogfood team's own self-host briefs. The
serde-attribute trick (rename internally, alias on the wire) adds a
permanent split-brain. The cost of renaming is high; the cost of staying
with `target_repo` is low (it is already the dominant term). **Strongly
opposed to any rename in any brief.**

### Migration plan (prose)

| Brief | Touches | New code | Existing call sites changed | Acceptance |
|---|---|---|---|---|
| 1 (this council's verbs) | `specs/concepts/target_repo.md` (CREATE), `crates/orchestrator-types/src/target_repo.rs` (CREATE), `crates/orchestrator-types/src/brief.rs` (UPDATE — add accessor), `crates/orchestrator-types/src/lib.rs` (UPDATE — re-export), `daemon.rs:196` + `shipper_runner.rs:27` migrate to `clone_url_for`, `anchor_resolver.rs:50` migrates to method, daemon's 4 `target_repo` reads migrate to accessor; 3 cypher rules under `.cfdb/queries/` (CREATE) | `pub struct TargetRepo(String)` + `Brief::target_repo() -> Option<&TargetRepo>` + `TargetRepo::slug()` + `clone_url_for()` | 7 sites in 5 files (5 daemon, 1 shipper helper, 1 anchor_resolver) | `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/arch-check.sh` |
| 2 | role-runner direct reads migrate to typed bundle helper | bundle helper `agentry-role-runtime::ParsedBundle::target_repo()` | 7-8 runner files | same as brief 1 |
| 3 | ban-rule for "no payload.get(\"target_repo\") outside accessor" + ban for "no `pointer_str_or` of `target_repo` outside helper" | one new cypher | zero (the migration in briefs 1+2 already drove violations to 0) | same as brief 1 |

Brief 1 sits at the "5 files + 7 cascading sites" boundary. Per
`feedback_brief_sizing`, this is the upper edge — split if the coder
self-review fails on the first dispatch. Reasonable to dispatch as one
brief and observe; the call sites are mechanical (substitution of one
pattern for another), so cascading-type-change risk is low.

### Brief verbs (brief 1)

**Topology choice: `agentry-self-host-v0`, version 1.**

Rationale: brief 1 touches `crates/orchestrator-types/src/brief.rs`
which is a foundational type whose serialization shape every role
parses. Both reviewers (mechanical AND claude) are needed here.
Mechanical catches clippy/test regressions across the workspace; claude
catches the "did you migrate ALL the call sites the verbs declared?"
verb-completeness check that the framing's invariant requires. The
4-role `agentry-bugfix-v0` topology drops claude reviewer — too risky
for a foundational-type change. `agentry-spec-edit-v0` (3 roles, no
reviewers) is for prose-only briefs; this brief is code + spec + cfdb,
not spec-only.

**Acceptance command:**

```
cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/arch-check.sh
```

Rationale: per `feedback_brief_acceptance_all_targets`, this brief
adds tests (TargetRepo unit tests, Brief::target_repo() accessor
test). `--all-targets` is required to lint test code. `arch-check.sh`
runs the 3 new cypher rules — they must show 0 violations on the
post-migration tree. Cannot use `quality-mech` because brief 1 touches
`orchestrator-types` (transitively rebuilds the whole workspace), so
`--workspace` and the scoped path are equivalent in cost.

**Verbs:**

```
CREATE specs/concepts/target_repo.md: full spec body per §2 above (concepts: TargetRepo, TargetRepoSlug; depends-on: BriefId, Brief; operational invariants section listing the four prose invariants below)

CREATE crates/orchestrator-types/src/target_repo.rs: pub struct TargetRepo(String); impl FromStr (parses "owner/repo", rejects empty owner, empty repo, repo containing slash — same rules as redis_io::parse_target_repo); pub fn slug(&self) -> String (replaces non-alphanumeric/underscore with underscore); pub fn owner(&self) -> &str; pub fn repo(&self) -> &str; pub fn clone_url(&self, forge_host: &str) -> String

UPDATE crates/orchestrator-types/src/lib.rs: add `mod target_repo; pub use target_repo::TargetRepo;` re-export at end of crate-root use list

UPDATE crates/orchestrator-types/src/brief.rs:114: add `pub fn target_repo(&self) -> Option<TargetRepo>` method on Brief that reads `self.payload.get("target_repo").and_then(|v| v.as_str()).and_then(|s| TargetRepo::from_str(s).ok())`

UPDATE crates/orchestrator-runtime/src/anchor_resolver.rs:50: replace pub fn sanitize_target_repo_slug body with a delegation to TargetRepo::slug; keep the pub fn signature for source-compat

UPDATE crates/orchestrator-runtime/src/redis_io.rs:457: delete parse_target_repo helper; route the one caller in fetch_profile (same file, line 404) through TargetRepo::from_str — split-brain elimination for the parsing predicate

UPDATE crates/orchestrator-runtime/src/daemon.rs:184: replace the 4 inline payload reads (lines 184, 956, 1360, 1403) with brief.target_repo() calls; preserve the per-site fallback semantics (return early on None, use empty string for the profile-fetch skip-condition site)

UPDATE crates/orchestrator-runtime/src/daemon.rs:196: replace the inline format!("https://{}/{}.git", ...) with the typed builder TargetRepo::clone_url(&forge_host)

UPDATE crates/agentry-role-runtime/src/shipper_runner.rs:27: replace push_url_credential_free body with a delegation to TargetRepo::clone_url; keep the pub fn signature for source-compat (caller in shipper-runner binary is unchanged)

CREATE .cfdb/queries/arch-ban-format-clone-url-outside-builder.cypher: cypher matching CallSite where callee_path = 'std::fmt::format' AND the macro arg literal contains the string "https://" followed by ".git" — restrict to caller.is_test = false AND cs.is_test = false AND NOT caller.qname =~ '.*::clone_url_for.*' AND NOT caller.qname =~ '.*TargetRepo::clone_url.*' (Note: cypher literal-string matching against macro args may need a different graph relationship — author with cfdb-expert lens on the pattern; intent is "ban clone-URL string-format outside the canonical builder")

CREATE .cfdb/queries/arch-ban-payload-target-repo-direct-read.cypher: cypher matching CallSite where the arg literal of payload.get is "target_repo" AND the caller is NOT Brief::target_repo (qname filter NOT caller.qname =~ '.*Brief::target_repo$')

CREATE .cfdb/queries/arch-ban-target-repo-slug-free-fn.cypher: cypher matching any callee_path = 'orchestrator_runtime::anchor_resolver::sanitize_target_repo_slug' (the free fn) — invokers must call TargetRepo::slug instead. Caller filter NOT caller.qname =~ '.*::sanitize_target_repo_slug$' (allow the body itself to compile-time forward; ban external invocations)
```

**PR title:**

```
feat(target_repo): canonicalize routing-key as TargetRepo type + cfdb fence (closes #<N>)
```

**PR body (verb-structured):**

```
## Why

target_repo is the routing key, cfdb keyspace key, credential-scope
key, workspace-mount target, and clone-URL source — but until this PR
it lives as an untyped JSON string read by 4 daemon sites and 7+ role
runners with 4 divergent fallback semantics. This PR introduces the
typed wrapper and migrates the 7 call sites that participate in URL
construction and slug derivation, leaving the role-runner reads for
brief 2 of the migration plan.

## Verbs

CREATE specs/concepts/target_repo.md
CREATE crates/orchestrator-types/src/target_repo.rs
UPDATE crates/orchestrator-types/src/lib.rs
UPDATE crates/orchestrator-types/src/brief.rs:114
UPDATE crates/orchestrator-runtime/src/anchor_resolver.rs:50
UPDATE crates/orchestrator-runtime/src/redis_io.rs:457
UPDATE crates/orchestrator-runtime/src/daemon.rs:184,196,956,1360,1403
UPDATE crates/agentry-role-runtime/src/shipper_runner.rs:27
CREATE .cfdb/queries/arch-ban-format-clone-url-outside-builder.cypher
CREATE .cfdb/queries/arch-ban-payload-target-repo-direct-read.cypher
CREATE .cfdb/queries/arch-ban-target-repo-slug-free-fn.cypher

## Wire compatibility

The brief.payload JSON shape is UNCHANGED. The accessor lazily parses
on read. yg/agentry briefs in flight, replayed from Redis, or
dispatched by older captain CLI binaries continue to work. This is the
non-negotiable invariant from §3.

## Acceptance

cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/arch-check.sh

The arch-check.sh run loads the 3 new cypher rules from
.cfdb/queries/ (no script change — the loop at scripts/arch-check.sh:23-45 picks them up
automatically). 0 violations expected on the post-migration tree.
```

**`max_wall_seconds: 1500`.** Brief touches `orchestrator-types`, which
forces a workspace-wide rebuild on the reviewer-mechanical's
`CARGO_TARGET_DIR`. Default 900s is too tight; 1500s gives 25 minutes
end-to-end (coder claude prompt + cargo workspace rebuild + 4 cypher
rules + reviewer-claude pass + shipper push + ci-watcher poll).

### Invariant the spec MUST carry

> *"The dogfood team's own use of `target_repo: \"yg/agentry\"` MUST
> remain wire-compatible across all migration briefs in this canonical
> sequence. The JSON payload shape is `{\"target_repo\":
> \"<owner>/<repo>\", ...}` and remains valid input to the daemon
> until further notice. Renaming the JSON key, adding a required
> top-level `target_repo` field on `Brief`, or removing the
> `payload.target_repo` key are all FORBIDDEN until a separate council
> ratifies the wire-shape change with a documented compatibility
> window."*

**Why:** target_repo IS the routing key the dogfood team uses to clone
agentry. Briefs are signed with a signing key bound to the JSON wire
shape (B6a anchor resolution, B6b reject-mode); any change to the JSON
shape silently invalidates every signed brief in flight. Per CLAUDE.md
§1, no break-glass exception for this brief — the cutoff is in effect
and a wire-incompatible change would brick the dogfood team. The brief
that lands the typed accessor MUST be wire-compatible end-to-end.

## §3 — Non-negotiables

1. **No JSON wire change in brief 1.** `brief.payload.target_repo`
   stays a string at the same JSON path. The accessor lazily parses on
   read. Adding a typed top-level `Brief::target_repo: Option<TargetRepo>`
   field is FORBIDDEN in this council's brief — that is a separate
   wire-versioning council.
2. **No big-bang migration of role runners in brief 1.** The 7+
   runners stay on direct payload reads until brief 2 ships a typed
   `ParsedBundle::target_repo()` accessor on `agentry-role-runtime`.
   **CONTESTED with clean-arch** (which may insist on layer-clean migration
   in one PR — that PR is too large per `feedback_brief_sizing`).
3. **No `target_repo` rename.** `routing_target`, `repo_ref`,
   `repository`, etc. are all forbidden. The wire key stays
   `target_repo`. **CONTESTED with anti-drift/naming** (which may push
   for a "clearer" name; the cost of rename is bricked dogfood team).
4. **Acceptance command MUST be the workspace-wide pair, not
   quality-mech.** Brief 1 touches `orchestrator-types` which is upstream
   of every workspace crate; quality-mech's reverse-dep walk will fall
   back to full workspace anyway, with extra metadata-walking overhead.
5. **Topology MUST be `agentry-self-host-v0`.** The 4-role bugfix
   topology drops claude reviewer; foundational-type changes need both
   reviewers. The 3-role spec-edit topology is wrong (this brief is
   code + spec + cfdb, not spec-only).
6. **The cfdb rule "ban payload.get(\"target_repo\") direct reads"
   MUST NOT ship in brief 1.** It would have non-zero violations after
   brief 1 because the 7+ role-runner reads remain. Per CLAUDE.md
   ban-rule discipline ("no baseline, no ratchet"), the rule ships in
   brief 3 after brief 2 migrates the runners. **CONTESTED with
   cfdb-expert** (which may want all rules in brief 1 — but that
   demands brief 1 also migrate 7+ runner files, blowing past
   `feedback_brief_sizing`).
7. **`sanitize_target_repo_slug` collisions are out of scope for brief
   1.** `yg/agentry` and `yg-agentry` both sanitize to `yg_agentry`;
   detecting this requires a registry lookup at slug-time, which
   couples the type to Redis. File a follow-up issue rather than
   smuggle this into brief 1.
8. **The `ProfileFetchError::MalformedTargetRepo` variant MUST keep its
   error message wire-shape**: `format!("malformed target_repo
   (expected `<owner>/<repo>`): {0}", target_repo.to_string())`. This
   string is matched by operator tooling per `feedback_brief_json_escape_traps`-style
   parsing; reformatting it is a silent break. Migration to
   `TargetRepo::from_str` MUST preserve the same error rendering.
9. **The `<unset>` vs `_unknown` vs `"yg/agentry"` vs `""`
   four-fallback drift MUST be resolved in brief 1.** The spec's
   operational-invariants section MUST declare ONE canonical fallback
   semantic for "missing target_repo" (recommendation: `None`-typed
   accessor + each call site decides its own behavior; no string
   sentinel anywhere in the new code). **CONTESTED with ddd-lens** (which
   may want a typed `TargetRepo::Unknown` variant).
10. **Brief verb format MUST match `docs/dogfood-protocol.md`
    line 145-149 exactly:** `CREATE <crate>:<file>[:<line>]`,
    `UPDATE <crate>:<file>:<line>`, etc. The verb listing above uses
    this format. The PR body verbs MUST round-trip through the
    coder-precommit verb-completeness LLM check; one missed verb is a
    Blocker per `dogfood-protocol.md:106-117`.
