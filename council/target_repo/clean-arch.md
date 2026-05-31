# clean-arch lens verdict — target_repo

## §1 — Archaeology (clean-arch view)

### Dependency graph today

The workspace has two principal crates in scope:

- `orchestrator-types` (`crates/orchestrator-types/Cargo.toml`) — pure value
  types, serde, uuid, chrono. No reqwest, no redis, no tokio runtime. This is
  the domain layer.
- `orchestrator-runtime` (`crates/orchestrator-runtime/Cargo.toml`) — depends
  on `orchestrator-types` plus redis, reqwest, tokio, rusqlite, base64. This is
  the adapter/application layer.

Current dependency direction: `orchestrator-runtime` → `orchestrator-types`.
Correct. No inversion here.

### Where target_repo parsing lives — and why that is a violation

**Three independent parsing functions exist across two crates, none in the domain layer:**

1. `crates/orchestrator-runtime/src/redis_io.rs:457` — `fn parse_target_repo(target_repo: &str) -> Result<(&str, &str), ProfileFetchError>`
   - Private function, returns borrowed slices
   - Validates `owner.is_empty() || repo.is_empty() || repo.contains('/')` at line 461
   - Error type `ProfileFetchError` at lines 367-384 carries `reqwest::Error` and
     `base64::DecodeError` — transport error types in the parsing return type

2. `crates/orchestrator-runtime/src/anchor_resolver.rs:50` — `pub fn sanitize_target_repo_slug(target_repo: &str) -> String`
   - Independent slug derivation; replaces non-alphanumeric with `_`
   - No validation — accepts malformed input silently (documented at line 47: "daemon callers pre-validate before reaching here")
   - Called from `anchor_resolver.rs:32` and `intake_validation.rs:91`

3. `crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs:274` — `fn split_target_repo(target_repo: &str) -> (String, String)`
   - Third independent implementation in a role-runner bin
   - Also re-exported from `crates/agentry-role-runtime/src/shipper_runner.rs:266` and used by `shipper_runner.rs:46`
   - No validation — returns empty strings on missing `/`

**This is a Dependency Rule violation of a specific kind:** domain parsing logic
lives exclusively in adapter/application layer crates. The inner layer
(`orchestrator-types`) cannot call any of these parsing functions because doing
so would introduce an outward dependency. When a `Brief` is constructed, there
is no way to express a validated `target_repo` — the `payload` field at
`crates/orchestrator-types/src/brief.rs:75` is `serde_json::Value`, and
`Brief.project` at line 71 is `Option<String>`, not a typed routing key.

### Port purity violation in fetch_profile

`crates/orchestrator-runtime/src/redis_io.rs:397-408`:

```
pub async fn fetch_profile(
    target_repo: &str,
    ...
) -> Result<Option<Profile>, ProfileFetchError>
```

`ProfileFetchError` at lines 367-384 includes:
- `Base64(#[from] base64::DecodeError)` — codec type from the `base64` crate
- `Network(#[from] reqwest::Error)` — HTTP transport type

This function is the de facto port for "retrieve profile for a repo." Its error
type bleeds transport-layer types (`reqwest`, `base64`) into the signature. Any
caller that pattern-matches on `ProfileFetchError` variants is forced to depend
on these infrastructure crates. This is a port purity violation: a port method's
error surface must express only domain-level failure modes (`NotFound`,
`Malformed`, `Unavailable`), not infrastructure types.

### The silent `_unknown` fallback

`crates/orchestrator-runtime/src/intake_validation.rs:53-55`:

```
let target = brief.payload.get("target_repo")
    .and_then(|v| v.as_str())
    .unwrap_or("_unknown");
```

A missing routing key silently becomes `"_unknown"`. This means intake passes
for a brief with no `target_repo` at all. The cfdb keyspace `_unknown` will
always return zero results for any anchor resolution. This is not a missing
field fallback — it is a silent failure that looks like a successful validation.
From a clean-arch perspective, the absence of a typed routing key in the domain
type is what enables this: if `Brief` carried a `TargetRepo` field, the type
system would force callers to supply one.

### Where target_repo strings are constructed (composition root question)

`crates/orchestrator-runtime/src/bin/captain.rs:40,118,208-229`: CLI args
`target_repo: String` at lines 40 and 118, assembled into a JSON payload at
line 229. This is the principal composition root — the captain CLI collects
user input and writes it into the payload.

`crates/agentry-role-runtime/src/bin/auditor_claude_runner.rs:768,801,828`:
Hardcoded string literals `"target_repo": "yg/agentry"` in role-runner bins.
These are inlined construction sites, not in any composition root.

`crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs:78`:
`pointer_str_or(&bundle, "/brief/payload/target_repo", "yg/agentry")` — a
fallback literal in a role-runner bin, far from any composition root.

**Clean architecture requires target_repo strings to be constructed and
validated exactly once, at the composition root (captain CLI intake), and then
carried as a typed value.** Currently, string construction is scattered across
at least five sites in two crates.

### What would change if TargetRepo lived in orchestrator-runtime instead of orchestrator-types

`orchestrator-runtime` depends on `orchestrator-types`. If `TargetRepo` lived
in `orchestrator-runtime`:
- `Brief` in `orchestrator-types` could not reference `TargetRepo` (outward
  dependency — Dependency Rule violation)
- `Project` in `orchestrator-types/src/project.rs` could not reference
  `TargetRepo` (same violation)
- Role-runner crates that need the type would have to depend on
  `orchestrator-runtime`, pulling in reqwest, redis, rusqlite, tokio into every
  role binary — transitive bloat with no benefit

**This is the decisive structural argument: `TargetRepo` must live in
`orchestrator-types`.** Placing it in `orchestrator-runtime` would force every
consumer to depend on the full adapter layer. Placing it in `orchestrator-types`
adds zero new outward dependencies — that crate already carries `serde`,
`thiserror`, `uuid`, `chrono`, all of which are appropriate for a domain value type.

### The three shapes from a layering perspective

- **Shape A** (`"yg/agentry"` bare string in JSON payload): exists only in
  adapter layer (payload parsing). Domain layer knows nothing about it.
- **Shape B** (`Project.repo_url: Option<String>` at `project.rs:59`): exists
  in domain layer but is typed as `Option<String>` — no parse/validation at
  declaration site, full URL with no round-trip to slug form.
- **Shape C** (`Project.forges: Vec<String>` at `project.rs:47`): a list, not a
  single routing key; carries forge prefix. Partially in domain layer, but as an
  untyped `Vec<String>`.

None of the three shapes is a domain-layer typed value with validated structure
and a canonical parse path.

---

## §2 — Proposed spec contribution

### Concept headings and type declaration

```markdown
## TargetRepo

- depends on: Brief
- depends on: Project

A validated `owner/repo` routing key that identifies the repository a brief
acts on. Canonical form is forge-qualified: `<forge-id>:<owner>/<repo>`. The
forge-id prefix follows the same vocabulary as `Project.forges`.

```rust
pub struct TargetRepo {
    pub forge: String,
    pub owner: String,
    pub repo: String,
}
```

`TargetRepo` implements `FromStr` (parses `<forge>:<owner>/<repo>` and the
legacy bare `<owner>/<repo>` form with forge defaulting to config).
`TargetRepo` implements `Display` producing the canonical
`<forge>:<owner>/<repo>` string.

### TargetRepoParseError

```rust
pub enum TargetRepoParseError {
    MissingOwner,
    MissingRepo,
    AmbiguousForge,
    TooManySlashes,
}
```

This error type contains zero infrastructure types. Transport failures
(`reqwest::Error`, `base64::DecodeError`) belong on the function that performs
network I/O, not on the parse result.
```

### Operational invariants (not enforced by graph-specs)

- `TargetRepo` is constructed exactly once per brief, at the composition root
  (captain CLI intake), from user-supplied string input via `FromStr`.
- After construction, `TargetRepo` is passed through all layers as a typed
  value; no layer re-parses the `owner/repo` string from scratch.
- `fetch_profile` and `fetch_profile_url` accept `&TargetRepo`, not `&str`,
  so the parsing contract is satisfied before the HTTP call.
- `ResolverContext::for_target_repo` accepts `&TargetRepo`; `sanitize_target_repo_slug`
  is called on `TargetRepo::slug()` (a derived method), not on an unvalidated
  string.
- `ProfileFetchError` carries no infrastructure types in its variants; transport
  errors are wrapped in an opaque `Unavailable(String)` variant.
- `Brief.payload` may carry `target_repo` as a JSON string for wire
  compatibility with existing briefs. `Brief::target_repo()` is the typed
  accessor; `payload.get("target_repo")` is banned outside that accessor by
  cfdb rule.

### Decision recommendations

**Decision 1 (canonical shape) — Option C (both):**
`TargetRepo` is the routing key. `Project` is the policy envelope that may
reference one or more `TargetRepo` values via `forges`. A brief carries
either a `project: ProjectSlug` (resolved server-side) OR a bare
`target_repo` payload field (transitional). The domain type is `TargetRepo`;
the transitional JSON string is a wire encoding, not the canonical form.

**Decision 2 (value content) — forge-qualified structured value:**
`{ forge: String, owner: String, repo: String }`. The forge field is required
(defaulting to the configured forge at parse time when omitted from the wire
string). This matches `Project.forges` vocabulary, eliminates the need for
forge resolution at every use site, and enables a lossless round-trip to the
forge-API URL pattern `https://<forge_host>/api/v1/repos/<owner>/<repo>/...`.
A forge-qualified structured value is the only form that is self-contained as a
routing key.

**Decision 3 (where the type lives) — `orchestrator-types/src/target_repo.rs`:**
New module, separate from `brief.rs` and `project.rs`. The type is
independently testable and independently usable by `Project`, `Brief`, and role
runners. Co-locating it with `Brief` or `Project` would imply it is subordinate
to one of them; it is not.

**Decision 4 (migration) — parallel typed accessor:**
Add `Brief::target_repo() -> Option<TargetRepo>` that parses
`payload.get("target_repo")`. Ban new `payload.get("target_repo")` call sites
via cfdb rule. Existing call sites migrate brief-by-brief under a sweep brief.
Big-bang migration is ruled out per CLAUDE.md.

**Decision 5 (cfdb invariants) — see §3 for the specific rules.**

**Decision 6 (naming) — `TargetRepo`:**
The name `target_repo` matches ubiquitous language across all existing specs and
call sites. Converting to `RoutingTarget` or `RepoRef` would require renaming
60+ references with no semantic gain. The cfdb ban should eliminate the
competing names (`repo_url` as a routing key, `forges` as a routing key,
`clone_url` as a routing key) rather than rename `target_repo` itself.

---

## §3 — Non-negotiables

1. `TargetRepo` MUST live in `orchestrator-types`, not `orchestrator-runtime`.
   Any placement in `orchestrator-runtime` creates an outward dependency for
   every crate that needs the type.

2. `TargetRepo` MUST be a structured value `{ forge, owner, repo }`, not a
   newtype over `String`. A `String` newtype defers parsing to callers and
   reproduces the current split-brain: three parsing functions, three validation
   logics.

3. `TargetRepoParseError` MUST contain zero infrastructure types. The current
   `ProfileFetchError` mixing `reqwest::Error` and `base64::DecodeError` with
   `MalformedTargetRepo` is a port purity violation that must be resolved by
   splitting the error enum. `CONTESTED` — the agentry-expert lens may argue
   that `ProfileFetchError` is fit for purpose as-is given migration cost.

4. `fetch_profile` signature MUST eventually accept `&TargetRepo` instead of
   `&str`. The migration path (parallel accessor → cfdb ban on string form) is
   the accepted mechanism; the end state is non-negotiable.
   `CONTESTED` — agentry-expert may prefer to keep `&str` to avoid churning the
   profile fetch call sites.

5. The silent `_unknown` fallback at `intake_validation.rs:53-55` MUST be
   eliminated. A brief with no `target_repo` must fail intake validation, not
   silently succeed with a keyspace that always returns zero results.

6. `sanitize_target_repo_slug` MUST become a method on `TargetRepo` (e.g.,
   `TargetRepo::slug() -> String`), not a free function on `&str`. Free-function
   form allows callers to pass arbitrary unvalidated strings.

7. `split_target_repo` in `agentry-role-runtime/src/bin/ci_watcher_runner.rs:274`
   and `agentry-role-runtime/src/shipper_runner.rs:266` MUST be deleted and
   replaced with `TargetRepo::from_str` + field access. These are duplicate
   parsing implementations in the adapter layer.

8. The cfdb ban on `payload.get("target_repo")` outside the typed accessor is
   the enforcement fence; it must return zero violations on the day the spec
   lands, meaning the accessor must exist before the ban rule is committed.
   `CONTESTED` — cfdb-expert lens owns the exact query shape; this item states
   the requirement, not the Cypher.
