---
status: draft
code_landing_pr: null
note: >
  Forward-looking spec — per-brief per-target_repo cryptographic secret
  resolution (roadmap N7 multi-tenant isolation, next-self-extending-fleet.md /
  next-next-admiral-captain-hierarchy.md; beyond the current roadmap horizon).
  None of its declared types (SecretResolver, ResolveCtx, ResolvedSecrets,
  ResolveError, OrgKey, ProjectKey, DeriveProjectKey, KdbxSecretResolver) exist
  on develop: the spec landed code-free (89bfeb1), and the only implementing
  code (keys.rs, 51d9787) lived on develop_corrupted and was dropped in the
  reseed (#1396), never recovered. Moved specs/concepts/ -> specs/drafts/ per
  #1611 (graph-specs context_without_cohesion_unit) so the gate stops demanding
  pub types that do not yet exist. Promote back into specs/concepts/ in the SAME
  PR that lands the implementing pub items, per specs/dialect.md ### Drafts.
---

# Secret resolver

The bounded context that resolves API keys and other per-brief secrets
at dispatch time, scoped to one `target_repo` and dropped after the
runner container is spawned. Replaces the daemon-wide-singleton model
where every project sees the same `GITEA_TOKEN` / `MISTRAL_API_KEY` /
LLM keys — that pattern leaks one project's credentials into every
neighbour's runner and is the antithesis of multi-tenant isolation.

A brief for `target_repo = yg/qbot-core` resolves its own
project-scoped credentials, no neighbour sees them, and the resolution
result lives in process memory only between the resolver call and the
`podman run` that consumes it.

#### Architecture

Three on-disk components and one in-memory shape. The KeePassXC
binding strategy is fixed: implementations shell out to
`keepassxc-cli show --no-password --key-file <derived_key_path>`
(operator's established workflow per `~/.claude/CLAUDE.md`
`feedback_credentials_in_keepassxc`). The `keepass` crate is rejected
— no stable 1.x release, cryptographic-dependency churn risk on every
minor bump. Subprocess overhead is one fork per brief at dispatch
time, far below the brief's per-step budget.

Implementation introduces three new workspace dependencies:
`secrecy = { version = "...", features = [...] }` for `SecretString`,
`hkdf` for the derivation function, `sha2` for the underlying hash.
All three are added to `[workspace.dependencies]` in the root
`Cargo.toml` and consumed by `orchestrator-infra` only.

**Org keyfile** — `~/.config/agentry/secrets/org.key`, mode 0600,
host-local, NOT committed. The single secret-on-disk. 32 random bytes,
generated at host setup. Bootstrap is operator-side; backup is operator
discipline. Future hardening: wrap with `systemd-creds encrypt
--with-key=tpm2` so the keyfile itself is decryptable only on the bound
host's TPM — same on-disk file shape, different trust root. Out of scope
for the initial spec; tracked as a follow-up under `#### OrgKey`
rotation prose.

**Common `.kdbx`** — `~/.config/agentry/secrets/common.kdbx`. Holds
daemon-wide secrets (Redis password, signing key, internal forge
admin token if any). Unlocked by `derive(org_key, "common")`. The
hygiene-ledger inventory in `specs/concepts/secrets.md` enumerates
which entries live here.

**Per-project `.kdbx`** — `.agentry/secrets.kdbx` checked into each
`target_repo`. Holds project-scoped credentials (the forge token for
THIS forge, the LLM API key for THIS project's tier, any project-private
service tokens). Unlocked by `derive(org_key, target_repo)`. Different
target_repo, different derived key, different cipher trust domain —
compromise of one project's plaintext yields zero help decrypting
neighbours.

**Resolved bag** — `ResolvedSecrets`, an in-memory map of
`String` -> `SecretString`. Constructed once per brief, consumed by
the spawner's `--env` injection, dropped immediately after `podman run`
returns the container handle. Never serialized, never logged.

#### Resolution flow

At brief dispatch the daemon invokes
`SecretResolver::resolve_for_brief(&ResolveCtx)`:

1. Derive `project_key = HKDF(org_key, target_repo)`.
2. Locate the materialized target_repo workspace (already populated by
   `repo_materialization`); read `<workspace>/.agentry/secrets.kdbx`.
3. Unlock the project `.kdbx` with `project_key`. Missing file is
   `Ok(empty)`, not an error — projects without secrets are valid.
4. Derive `common_key = HKDF(org_key, "common")`, unlock
   `common.kdbx`, read the entries that the brief's role
   `passthru_env` list names.
5. Merge: project entries override common entries on name collision
   (per-project wins).
6. Return `ResolvedSecrets` to the spawner. The spawner threads
   `--env NAME=VALUE` args from the bag, then the bag drops.

The resolver runs ONCE per brief; the spawner consumes once; the bag
is unrooted from any long-lived structure. No daemon-process global
holds resolved secrets; no cross-brief cache.

#### What this displaces

Bare `std::env::var("GITEA_TOKEN")` calls in `daemon.rs`,
`captain_freshness.rs`, `fsm_merge_status.rs` — all 6 sites — and bare
`MISTRAL_API_KEY` reads. None of these belong outside the resolver
once the resolver exists. The cypher
`.cfdb/queries/arch-ban-env-var-outside-config.cypher` (forthcoming,
zero-violations-at-landing) fences them.

`apply_passthrough_env` in `spawner.rs:944` — the existing
`std::env::var(var_name)` loop over `role.passthru_env` — is REMOVED
and REPLACED with `ResolvedSecrets` threading. The two code paths
MUST NOT coexist post-migration: the resolver is the sole reader, the
spawner the sole consumer. Adding a resolver layer alongside the
existing env-loop loop is forbidden; the migration brief deletes the
loop in the same change that introduces the resolver call.

Daemon-wide `cfg.forge.token` and `cfg.watchdog.api_key` singletons —
the shape proposed in closed PR #1236 — are explicitly NOT introduced.
They preserve the singleton failure mode this resolver exists to
eliminate.

#### SecretResolver

Port trait. The single entry point that production code calls to obtain
per-brief secrets. The trait is exhaustive — any future credential the
daemon needs to inject MUST flow through this surface.

```rust
#[async_trait]
pub trait SecretResolver: Send + Sync {
    async fn resolve_for_brief(
        &self,
        ctx: &ResolveCtx,
    ) -> Result<ResolvedSecrets, ResolveError>;
}
```

The implementation backed by KeePassXC + the org keyfile lives in
`orchestrator-infra`; tests use an in-memory fake that returns a
fixture map.

#### CompositionRoot

`DaemonAdapters` (in `crates/orchestrator-runtime/src/daemon.rs`)
grows one field:

```rust
secret_resolver: Arc<dyn SecretResolver + Send + Sync + 'static>,
```

Constructed exactly ONCE at daemon boot in the existing
`DaemonAdapters::build` (or equivalent constructor) call, alongside
the other adapters. The concrete adapter — `KdbxSecretResolver` in
`orchestrator_infra::secrets` — is the sole legitimate constructor.

No other construction site is permitted. The cypher fence
`.cfdb/queries/arch-ban-secret-resolver-construct-outside-adapters.cypher`
(forthcoming with zero-violations-at-landing) bans any other code
path from instantiating a `KdbxSecretResolver` or holding its
concrete type. Dispatch-path code receives the resolver via
`adapters.secret_resolver.clone()` and never via static, global, or
re-construction.

#### ResolveCtx

Input bundle for one resolution call. Carries:

- `target_repo: TargetRepo` — the brief's repo, used for project_key
  derivation and `.agentry/secrets.kdbx` lookup.
- `workspace_root: PathBuf` — where the target_repo's materialization
  was checked out for this brief.
- `requested_names: Vec<String>` — the env-var names the brief's role
  declares in its `passthru_env`. The resolver returns only these
  entries (no broadcast leak of unrelated secrets).

The resolver does NOT receive the role definition or the brief payload
directly; the daemon distills `ResolveCtx` from those. This isolates
the resolver from brief-shape churn.

**Non-brief callers deferred.** `workspace_root` presumes a
materialized target_repo workspace — the brief dispatch path. Future
non-brief consumers (webhook signature verification, dashboard
auth probe, sleeptime watchdog) need a different shape — typically a
`HostOnlyResolveCtx` that drops `workspace_root` and serves only
from `common.kdbx`. The non-brief surface is OUT OF SCOPE for this
spec; introducing it requires a separate spec amendment that names
the new ctx variant and the new fetch path. The current trait MUST
NOT be retrofitted with `Option<PathBuf>` to paper over the gap.

#### ResolvedSecrets

Output of one resolution. Map of `String` (env-var name) to
`SecretString` (redacted on `Debug`, dropped on `Drop`). Implements
`IntoIterator<Item = (String, SecretString)>` for the spawner's
`--env` threading. The type signature itself enforces "consume once,
drop": the following traits are FORBIDDEN on `ResolvedSecrets` and
must NOT be derived:

`Clone`, `Copy`, `Default`, `Debug`, `Display`, `Serialize`,
`Deserialize`, `Hash`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`.

(`Default` would yield a zero-entry bag whose API still exposes the
move semantics — innocuous in isolation but a footgun if a coder
later adds entries via a mut method; the spec forecloses it. `Hash`
and `Ord` would invite indexing by secret values, which leaks via
hash-collision and ordering side channels.)

#### ResolveError

Typed error surface. Variants:

- `OrgKeyMissing { path }` — the org keyfile is absent or wrong mode.
- `OrgKeyMalformed` — the keyfile exists but isn't 32 bytes.
- `CommonKdbxMissing { path }` — `common.kdbx` not found at
  expected location.
- `CommonKdbxUnlock { source }` — wrong derived key or corrupted file.
- `ProjectKdbxUnlock { target_repo, source }` — project `.kdbx`
  unlock failed; project-scoped error so a project-side credential
  rotation gone wrong doesn't surface as a daemon failure.
- `EntryNotFound { kdbx, entry_name }` — a requested name is in
  neither the project nor common stores. Distinct from
  `EntryEmptyValue` so an empty-string secret (deliberate) is a
  different error class than a missing entry (configuration gap).

The daemon treats `ProjectKdbxUnlock` and `EntryNotFound` as
brief-level failures (verdict `rework_needed` with a structured
Blocker), not daemon-level failures.

#### OrgKey

Typed wrapper for the 32-byte org keyfile contents. Constructed by
`OrgKey::load(path)` which validates mode 0600 and length; rejects
otherwise. The mode check uses `std::os::unix::fs::PermissionsExt`
gated by `#[cfg(unix)]`, mirroring the established pattern in
`crates/orchestrator-infra/src/permit.rs:33,46` and
`webhook.rs`. The daemon is Linux-only (Podman, systemd-creds); the
`#[cfg(unix)]` gate is the established expression of that
platform binding.

The forbidden-derives set for `OrgKey` is:

`Clone`, `Copy`, `Default`, `Debug`, `Display`, `Serialize`,
`Deserialize`, `Hash`, `PartialEq`, `Eq`.

`Drop` is implemented to zeroize the byte buffer on release (via
`zeroize::Zeroize` from the `secrecy` crate dep tree).

The only consumer is the resolver's derivation function.

**Naming acknowledgement.** `OrgKey` and `ProjectKey` are
intentionally implementation-bound names — they presume the HKDF
derivation contract. A future backend (e.g., `systemd-creds` + TPM
wrapping the keyfile, or HSM-backed root) introduces its OWN typed
wrappers under the same Drop/zeroize/no-leaky-trait contract; it
does NOT reuse these names. The trade-off is intentional: a
derivation-agnostic name (`MasterKey` / `ScopedKey`) would obscure
which protocol version a value belongs to.

Rotation: generate a new 32-byte file, re-encrypt every `.kdbx`
against the new derived keys, atomic-rename the keyfile in place,
redeploy. Rotation is operator-driven and infrequent; the spec does
not mandate automation.

#### ProjectKey

Typed wrapper for the per-project derived key. Constructed only by
`DeriveProjectKey::derive(&OrgKey, &TargetRepo) -> ProjectKey`. Same
`Drop`/zeroize/forbidden-derives shape as `OrgKey`. Lifetime is
function-scope at most — held across the `.kdbx` unlock then dropped.

The forbidden-derives set is identical to `OrgKey`'s. Comparing two
`ProjectKey`s for equality is structurally precluded by the absent
`PartialEq` — comparison would invite a timing-attack side channel.

#### DeriveProjectKey

Cryptographic-protocol surface for per-target_repo key derivation.
Owns the HKDF parameters as a versioned protocol; changing them is a
versioned migration with a companion spec amendment, NEVER a
refactor.

```rust
pub struct DeriveProjectKey;

impl DeriveProjectKey {
    pub fn derive(org: &OrgKey, target: &TargetRepo) -> ProjectKey {
        // HKDF-SHA256(salt = b"agentry-secrets-v1",
        //             ikm  = org.bytes(),
        //             info = target.to_string().as_bytes()) -> 32 bytes
        // wrapped in ProjectKey (zeroize-on-drop)
    }
}
```

Protocol parameters (binding):

- **Hash**: SHA-256.
- **Salt**: `b"agentry-secrets-v1"`. The `-v1` suffix is the protocol
  version. A protocol-v2 introduces salt `b"agentry-secrets-v2"`
  AND a companion spec amendment naming the migration path
  (re-encrypt every `.kdbx`, atomic rename, redeploy).
- **Info**: the canonical string form of `TargetRepo`
  (`{owner}/{repo}`).
- **Output length**: 32 bytes.

Determinism is a protocol invariant (see operational invariants
below). Tests that verify determinism use `secrecy::ExposeSecret`'s
`expose_secret()` to read the derived bytes — that escape hatch is
permitted in `tests/*.rs` ONLY (see INV-no-secret-logging).

#### Operational invariants

* INV-secret_resolver-resolve-once-per-brief: The resolver runs
  exactly ONCE per brief, at dispatch, BEFORE the runner container
  spawns. No re-resolution mid-brief, no per-step resolution, no
  long-lived cache across briefs. The dispatch path is the single
  call site.
  [prose-only: structural — daemon dispatch code has one
  `resolve_for_brief` invocation per brief; retire-when: never]

* INV-secret_resolver-no-cross-project-resolution: A brief whose
  `target_repo` is A MUST NOT resolve secrets scoped to target_repo
  B. The resolver takes one `ResolveCtx` per call; there is no batch
  API. Daemon code does NOT call the resolver for any target_repo
  other than the brief's own.
  [enforced-by: prose-only — function signature precludes the wrong
  shape; reviewer enforces single-call-per-brief at the dispatch
  site; retire-when: never]

* INV-secret_resolver-no-bare-env-var: Production code MUST NOT call
  `std::env::var` for any name that flows through ResolvedSecrets.
  The resolver is the sole reader; the spawner's `--env` injection
  is the sole consumer; the runner's container interior is the
  sole point where the value is again visible via `env::var`
  (Layer 4 of the configuration spec).
  [enforced-by: .cfdb/queries/arch-ban-env-var-outside-config.cypher
  (forthcoming with zero-violations-at-landing — bans bare env::var
  outside the resolver implementation file); retire-when: never]

* INV-secret_resolver-no-secret-logging: Resolved secret values MUST
  NOT appear in tracing output, log files, the audit/trace stream,
  or any persisted artifact. The `SecretString` type from the
  `secrecy` crate redacts on `Debug` and `Display` by default;
  using format strings on `ResolvedSecrets` entries is a fence
  violation.

  **`expose_secret()` carve-out.** The `secrecy::ExposeSecret::expose_secret()`
  method is permitted in EXACTLY two scopes:
  (a) `crates/orchestrator-runtime/src/spawner.rs` for assembling
  `--env NAME=VALUE` arguments to `podman run` — the one legitimate
  production consumer;
  (b) `tests/*.rs` files for determinism property tests on
  `DeriveProjectKey` and fixture assertions in the resolver impl
  tests.
  All other call sites are forbidden. A cfdb fence
  `.cfdb/queries/arch-ban-expose-secret-outside-resolver-consumers.cypher`
  (forthcoming with the resolver implementation brief) enforces
  the spawner-and-tests-only scope.
  [enforced-by: type signature — ResolvedSecrets does not implement
  Display; SecretString redacts on Debug; cypher fence for
  `expose_secret` call sites; retire-when: never]

* INV-secret_resolver-drop-after-spawn: The `ResolvedSecrets` bag
  is dropped (with `secrecy`'s zeroize-on-Drop semantics) immediately
  after `podman run` is invoked with the assembled `--env` args. The
  spawner does NOT retain the bag in any struct field, channel, or
  cache. The bag's scope is one async function in the dispatch path.
  [prose-only: structural — visible in the spawner's call sequence;
  reviewer enforces; retire-when: never]

* INV-secret_resolver-project-key-derivation-determinism: Same
  `OrgKey` + same `TargetRepo` MUST yield the same `ProjectKey`
  across daemon restarts. Without determinism, a project's `.kdbx`
  becomes unreadable after a daemon restart. The HKDF parameters
  (salt = "agentry-secrets-v1", info = target_repo.to_string()) are
  part of the protocol; changing them is a versioned migration, not
  a refactor.
  [prose-only: protocol invariant; tested by a property test that
  asserts derive(k, t) == derive(k, t) across two calls; retire-when:
  never — protocol versioning bumps the salt prefix, not the
  determinism rule]

#### Distinct from `secrets` (hygiene ledger)

`specs/concepts/secrets.md` is the per-secret inventory ledger: it
enumerates each secret the system uses, where it lives, who reads it,
and the rotation policy. `secret_resolver.md` is the resolution
mechanism: how the daemon obtains each secret at brief dispatch
time. They are complementary — secrets.md names the entries;
secret_resolver.md describes how those entries reach the runner.
Both specs hold simultaneously; no homonym.

#### Distinct from `configuration`

`specs/concepts/configuration.md` owns typed configuration — Redis
URLs, dashboard ports, forge default host, watchdog thresholds — none
of which are secrets in the threat-model sense (their exposure is
operational metadata, not credential leakage). The `Config` struct
and its env-loading apparatus are explicitly NOT the home for API
keys: those flow through `secret_resolver`, not through `Config`.
A `cfg.forge.token` or `cfg.watchdog.api_key` field is forbidden by
this spec.

#### Distinct from `profile`

`specs/concepts/profile.md` owns `.agentry/profile.toml` — per-project
DECLARATIVE configuration (tool packs, acceptance commands,
methodology gates). `secret_resolver` owns `.agentry/secrets.kdbx` —
per-project CREDENTIALS. They are sibling per-project surfaces:
profile is plaintext TOML committed openly; secrets.kdbx is encrypted
binary committed alongside but useless without the org keyfile.
Different fetch paths (profile via forge contents API at dispatch;
secrets via the materialized workspace), different decryption
requirements, different threat models.

#### Distinct from `spawner`

`secret_resolver` is the Published Language; `spawner` is the
Conformist. The resolver defines `ResolvedSecrets` as its output
contract; `spawner` consumes the bag by `IntoIterator` and threads
`--env NAME=VALUE` args, then drops the bag. The spawner does NOT
re-shape the contract, retain entries in struct fields, or expose
the bag onward. Any change to `ResolvedSecrets` is a resolver-side
change; the spawner adapts.

`spawner.rs:944` `apply_passthrough_env` — the legacy
`env::var(var_name)` loop — is the migration target named in `####
What this displaces`; post-migration the spawner reads only from
the resolver output.

