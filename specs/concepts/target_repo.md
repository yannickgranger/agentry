# Target repo

> Status: **draft**. Council-authored 2026-05-09 to canonicalize the
> routing-key concept currently scattered across `brief.payload.target_repo:
> String`, `Project.repo_url: Option<String>`, and `Project.forges:
> Vec<String>`. The typed surface (`TargetRepo`, `TargetRepoParseError`,
> `Brief::target_repo()`) lands in brief 1a; the security gates
> (intake REJECT for missing `target_repo`, owner-allowlist intersection,
> collision-resistant slug, typed clone-URL builder migration, removal of
> `unwrap_or("_unknown")` fallbacks) ship in brief 1b on top of this
> scaffold. Migration of the 60+ existing call sites proceeds brief-by-brief
> per the migration plan below; new ad-hoc construction is fenced by
> `.cfdb/queries/arch-ban-target-repo-*.cypher`.

`target_repo` names the repository a brief acts on. It is the routing
key for the daemon, the cfdb keyspace selector, the credential-scope
key, the workspace-mount target, and the forge-URL source. Until this
spec, the concept was invoked in seven other concept docs but DECLARED
in none — `brief.payload.target_repo` was a bare
`serde_json::Value::get("target_repo")` read with `.unwrap_or("_unknown")`
fallback, with three independent parse functions and a one-way slug
derivation that collided on legitimate inputs. This spec declares the
canonical type, its invariants, and the in-flight migration shape.

## TargetRepo

The routing-key value object. A `TargetRepo` carries the resolved
forge identity, owner, and repo name as typed fields (`forge`, `owner`,
`repo` — all `&str`-shaped).

Construction is monopolistic: `TargetRepo::from_str` is the sole
parser. It accepts both bare `owner/repo` (binding `forge` to a
placeholder constant in brief 1a — brief 1b / a follow-up Configuration
council swaps in real default-forge resolution from
`ForgeConfig.default_host`) and forge-qualified `forge:owner/repo`
(forward-compatible with the eventual Shape C migration on
`Project.forges[]`).

`TargetRepo::Display` emits the bare `owner/repo` form for wire
compatibility with existing brief payloads and dispatched briefs in
flight. A separate `TargetRepo::display_qualified()` method emits
`forge:owner/repo` for new internal call sites that want the
self-contained form.

Methods on `TargetRepo`:

- `forge(&self) -> &str` — the resolved forge identifier
- `owner(&self) -> &str` — the owner segment
- `repo(&self) -> &str` — the repo segment
- `slug(&self) -> String` — the filesystem- and keyspace-safe slug
  (collision-resistant — see Operational invariants)
- `clone_url(&self, forge_host: &str) -> String` — the canonical clone
  URL builder; the SOLE legitimate site for composing target_repo into
  a `https://.../<owner>/<repo>.git` string
- `cfdb_keyspace(&self) -> String` — the cfdb keyspace name (delegates
  to `slug()` today; method exists so future extension can change the
  derivation in one place)

`TargetRepo` implements `serde::Serialize` (emits the bare wire form)
and `serde::Deserialize` (delegates to `FromStr`). Round-trip is
preserved: a `TargetRepo` deserialized from the wire and re-serialized
produces the same bytes.

The daemon-side repo-resolution verbs that consume `TargetRepo` at
runtime live in `crates/orchestrator-runtime/src/repo_resolution.rs`
(landed via RFC daemon-marker-promotion ## Landing sequence ### Step 3).
Three qnames implement this surface:

- `repo_resolution::resolve_repo_for_brief` — resolves the
  `(repo_url, base_branch)` tuple for the brief's workspace allocation;
  prefers a `Project` Redis record when `brief.project` is set, falls
  back to `brief.payload.target_repo` + `brief.payload.base_branch` for
  the legacy path.
- `repo_resolution::fetch_brief_profile` — resolves
  `.agentry/profile.toml` from the target_repo via the forge contents
  API; result is `Option<Profile>` (absent or unreachable profile
  downgrades to role defaults, never fatal).
- `repo_resolution::forge_url` — builds the token-bearing forge URL for
  the FIRST bare clone; the SOLE legitimate token-injection site in the
  daemon. Composes the URL via `TargetRepo::clone_url` (closes vector
  G3) then rewrites the scheme to carry `oauth2:<GITEA_TOKEN>`.

## TargetRepoParseError

Typed parse error for `TargetRepo::from_str`. Variants distinguish
the failure modes a malformed routing key can take: `Empty`,
`MissingOwner`, `MissingRepo`, `OwnerInvalidChars`, `RepoInvalidChars`,
`OwnerStartsWithDotOrDash`, `RepoStartsWithDotOrDash`,
`OwnerBoundaryUnderscore` (owner starts or ends with `_` — forbidden so
the slug derivation is injective across boundary-underscore variants),
`RepoBoundaryUnderscore` (repo starts or ends with `_` — same reason),
`TooLong`, `UnknownForgePrefix`.

Variant carries no payload — the error is structural, not contextual.
Callers needing context (e.g. `ProfileFetchError::MalformedTargetRepo`)
wrap the variant with their own context layer; the error type itself
contains zero infrastructure types (no `reqwest::Error`, no
`base64::DecodeError`, no `serde_json::Error`). This is a port-purity
fix from the current `redis_io::ProfileFetchError` enum which mixes
parse errors with transport errors.

#### Operational invariants

- INV-target_repo-construction-monopolistic: **Construction is monopolistic.** Every
  `TargetRepo` in production code is constructed by `TargetRepo::from_str`
  or its serde `Deserialize` impl (which delegates to `from_str`). No
  alternative parse paths in production code; legacy free-fn parsers
  (`parse_target_repo`, `sanitize_target_repo_slug`) are fenced by the
  cfdb rules below — the slug free-fn remains as a transitional bridge
  with a single migration-window caller (`for_target_repo`) that
  delegates to `TargetRepo::slug()` for valid inputs.
  [enforced-by: cfdb rule (.cfdb/queries/arch-ban-target-repo-*.cypher — the two fence rules mentioned in the H1); retire-when: never]

- INV-target_repo-wire-shape-bare-owner-repo: **Wire shape is bare `owner/repo`.**
  `brief.payload.target_repo` is a JSON string in `<owner>/<repo>` form.
  In brief 1a the forge identity is bound to a placeholder constant
  (`agency-default`) at parse time and captured into the typed value;
  brief 1b (or a follow-up Configuration council) replaces the
  placeholder with real default-forge resolution from
  `ForgeConfig.default_host`. The wire shape itself is preserved across
  every dispatched brief in flight.
  [enforced-by: prose-only — TargetRepo::Serialize emits bare owner/repo form; behavioural coverage in target_repo round-trip tests; retire-when: tier0-wire-shape-newtype]

- INV-target_repo-charset-and-shape: **Charset and shape (parse-time validation).**
  Owner and repo each match `^[A-Za-z0-9._-]{1,64}$`; neither
  starts with `.` or `-`. Total length ≤ 200 bytes. `TargetRepo::from_str`
  enforces the rule today. Brief 1b adds intake REJECT so failing inputs
  never reach slug derivation, clone-URL construction, or permit-mint;
  in 1a the validator is reachable but not yet hooked to intake.
  [enforced-by: prose-only — TargetRepo::from_str validation at crates/orchestrator-types/src/target_repo.rs; behavioural coverage in target_repo parse tests; retire-when: never]

- INV-target_repo-no-unknown-fallback: **No `_unknown` fallback.**
  A brief whose payload lacks `target_repo` is rejected at intake with
  `IntakeError::MissingTargetRepo`; the `_unknown` keyspace and fallback
  slug are removed. `Brief::target_repo()` returns `Option<TargetRepo>`
  because `payload.target_repo` may be absent, non-string, or fail
  `TargetRepo::from_str` — `None` maps to `IntakeError::MissingTargetRepo`
  at intake; there is no permissive fallback.
  [enforced-by: prose-only — IntakeError::MissingTargetRepo at intake; behavioural coverage in intake_validation tests; retire-when: never]

- INV-target_repo-owner-allowlist-intersection-at-intake: **Owner-allowlist intersection at intake.**
  The brief's `target_repo.owner()` is required to be
  present in `cfg.forge.allowed_owners` before intake admits the brief.
  Out-of-allowlist owners are rejected before clone, extract, or
  spawn — defense in depth ahead of the permit-broker
  `forge:write:<owner>/*` gate.
  [enforced-by: prose-only — intake_validation rejects out-of-allowlist owners; retire-when: never]

- INV-target_repo-slug-derivation-collision-resistant: **Slug derivation is collision-resistant.**
  `TargetRepo::slug()` first encodes `_` → `__` in the
  input, then applies the byte map (replace non-alphanumeric/`_` with
  `_`), making derivation injective over `[A-Za-z0-9._-]/[A-Za-z0-9._-]`.
  The `OwnerBoundaryUnderscore` / `RepoBoundaryUnderscore` parse
  rejections complete the collision-resistance proof — segments may not
  start or end with `_`, so the single-`_` separator in the slug is
  unambiguous (see proof comment in `TargetRepo::slug` in
  `crates/orchestrator-types/src/target_repo.rs`).
  [enforced-by: prose-only — TargetRepo::slug + OwnerBoundaryUnderscore/RepoBoundaryUnderscore parse rejections constitute the proof; retire-when: never]

- INV-target_repo-no-raw-interpolation-into-urls: **No raw `target_repo` interpolation into URLs.**
  Clone-URL construction will go through
  `TargetRepo::clone_url(&forge_host)`; the pattern
  `format!("https://...{target_repo}.git")` will be forbidden in
  production code. Brief 1a defines the `clone_url` method on the typed
  value but does NOT migrate the existing daemon and shipper call sites
  to use it. The token-exfiltration vector at `daemon.rs:1470-1475`
  where a `target_repo` like `yg/agentry@evil.example.com/foo` could
  redirect the token-bearing clone to an attacker-controlled host
  remains open until brief 1b lands.
  [enforced-by: cfdb rule (anti-pattern: format!("https://...{target_repo}.git") fenced by .cfdb/queries/arch-ban-raw-target-repo-url-format.cypher if landed; otherwise prose-only); retire-when: never]

- INV-target_repo-brief-target-repo-sole-accessor: **`Brief::target_repo()` is the sole accessor.**
  Brief 1a adds the lazy
  `Brief::target_repo()` accessor on `orchestrator-types::brief`.
  Direct `brief.payload.get("target_repo")` outside that module
  becomes a cfdb ban-rule violation after the role-runner sweep
  completes (brief 3 of the migration). Until then it is an
  operational invariant for new code only.
  [enforced-by: cfdb rule (.cfdb/queries/arch-ban-brief-payload-target-repo-direct-read.cypher — the brief 3 ban rule); retire-when: never]

#### Boundary notes

- **`Project.repo_url` is a derived field.** Will be computed from the primary `TargetRepo`
  + forge host at workspace-allocation time, not stored independently.
  Slated for removal in a follow-up Project/Registry council.

- **`Project.forges[]` is a different concept.** A 1:N enumeration of forge
  identities the project participates in, NOT a list of routing keys.
  NOT a synonym for `target_repo`. The forge-prefixed shorthand
  `agency:yg/qbot-core` lives there as a project-level enumeration;
  the per-brief routing key is always a single `TargetRepo`.

> See `docs/context-map.md` § Target Repo as Published Language for the cross-context relationships of this concept (extracted 2026-05-23).

> See `docs/ubiquitous-language.md` § Target Repo for the alias / synonym-ban policy (extracted 2026-05-23).

