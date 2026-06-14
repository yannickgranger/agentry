# Intake validation

The bounded context that owns *the brief-level checks the daemon runs
between accepting a brief off Redis and dispatching it to a team*. Today
the surface is the contract validator (`validate_brief_contract` /
`validate_brief_contract_for_target`) plus the ref-resolution helpers
(`resolve_commit_sha` / `parse_ls_remote_sha`) the daemon uses to pin a
brief's `base_branch` to a concrete commit SHA before materialization.

The contract validator iterates a brief's assertion anchors and resolves
each against a `ResolverContext` (see `anchor_resolver.md`). The daemon
materializes the target repo at the resolved SHA via `materialize` (see
`repo_materialization.md`) and builds the `ResolverContext` from the
resulting per-(slug, sha) snapshot root, so the contract validator reads
exactly the cfdb keyspace + specs the snapshot co-derived.

## IntakeError

Brief 1b lands two pre-mint intake gates: the daemon admits a brief only
when its `payload.target_repo` parses through `TargetRepo::from_str` and
the parsed `owner` is in `cfg.forge.allowed_owners`. Both gates raise an
`IntakeError` variant — `MissingTargetRepo` for the absent / malformed
case (closes the URL-fragment injection vector by ensuring the daemon
never composes a clone URL from an unvalidated string) and
`OwnerNotAllowed { owner }` for a target_repo whose owner failed the
allowlist intersection. The daemon emits a `Failed` verdict plus a
`BriefRejected` trace event for each rejection and the brief is not
spawned. There is no permissive fallback — no `_unknown` keyspace, no
inline byte-map salvage. Permit-broker `forge:write` enforcement remains
the downstream defence-in-depth gate; `IntakeError` is the pre-mint
gate covering the `target_repo` / owner / topology checks. Each pre-mint
reject emits a reason-code string — the `kind` carried by
`Reason::IntakeRejected` — so not every reject is an `IntakeError`
variant: the substrate-auth probe's `SubstrateAuthDown` and
`SubstrateProbeUnrunnable` (see `## ProbeError`) are two such reason
codes, neither an `IntakeError` variant. After emitting the Failed verdict and the BriefRejected trace event, the daemon writes a terminal `BriefStateRecord` with `Reason::IntakeRejected { kind }` to the brief's `:state` key — this makes the orphan-detector and `cleanup_brief_at` treat intake-reject uniformly with FSM-terminal failures (closes the orphan accumulation source that #625 did not cover).

A third variant, `TopologyMissingVerifier { topology, anchor_kind }`,
enforces the `brief_contract.md` anchor-coverage invariant generically at
intake. For each `AnchorKind` (see `brief_contract.md ## AnchorKind`) that the
brief's `TaskShape::required_anchor_kinds()` names AND the brief's contract
actually carries, at least one role in the dispatch topology must declare that
kind in its `AgentRole.verified_anchor_kinds` (see `registry.md ## AgentRole`);
otherwise the brief is rejected pre-dispatch via the same intake-reject triple,
with `anchor_kind` recording which required kind was left uncovered. Topology
roles are resolved through `IntakePort::fetch_role` (keyed on `(name, version)`
per `team.roles`) — not a hardcoded role name and not the retired `role_kind`
string classifier — so the gate reads role **data** and the orchestration core
names no concrete role (the dependency inversion this drains: #758 forced an
edit to the most-stable crate just to add a verifier). Such a brief MUST be
dispatched on a topology that verifies every required anchor kind it carries —
otherwise the anchor is vacuous, the defense-in-depth that #748 lacked (a
verifier-less topology let two SHAs pass green->green, skipping the Reality
Gate). The gate sits as a sibling to the `target_repo` / owner gates in the
daemon run loop and runs only once the brief's team resolves; a team-resolution
failure falls through to the canonical team-validation error in `handle_brief`.
Per-role resolution failures are fail-open — WARN-logged and skipped from
coverage, mirroring the gate's existing `fetch_team` fall-through: topology
vacuity is judged from the already-fetched team, and a transient single-role
fetch error re-surfaces downstream rather than silent-shipping (distinct from
the #758 completed-Done drop).

## ProbeOutcome

Successful return from `auth_probe::check_substrate_auth`. `Fresh` is
the cache-hit branch — the 60s probe-cache key was present and intake
proceeded without a new claude shell-out. `HealthyAfterProbe` is the
cache-miss branch — the probe ran in this call and the substrate is
healthy; the cache key was just written so the next 60s of intakes
return `Fresh`.

## ProbeError

The reason `auth_probe::check_substrate_auth` refused to clear intake.
`CircuitBreakerOpen` — three consecutive failures inside the 60s
window flipped the `agentry:substrate:auth_down` key; intake rejects
without re-probing until the TTL elapses. `ProbeFailed { reason }` —
the probe timed out, exited non-zero, or returned unparseable JSON.
`BinaryNotFound { binary }` — the host `claude` binary was not found on
PATH at spawn (`ErrorKind::NotFound`): a MISCONFIGURATION, routed to the
distinct `SubstrateProbeUnrunnable` reject code (NOT `SubstrateAuthDown`)
so a PATH-missing binary stops mis-presenting as an expired token (the
2026-05-27 misdiagnosis). `AuthFailed { status, message }` — the probe
returned `is_error=true` and a 4xx auth status (401 / 403).
`Persistence { detail }` — a *transient persistence-class* Redis failure
(MISCONF / AOF-ENOSPC, IoError, TryAgain, ClusterDown, BusyLoading,
MasterDown — see `orchestrator_infra::errors::is_retryable`) that
survived the bounded exponential-backoff retry the intake-gating Redis
touches (`cache_fresh` / `circuit_open`) apply — `RETRY_BACKOFF_MS` =
`[1s, 2s, 4s, 8s]`, 5 attempts, ~15s ceiling. Routed to the distinct
`SubstratePersistenceDown` reject code so the 2026-05-27 03:35Z disk-
pressure incident (#1268) triages as `df -h` + AOF disk space, NOT a
rotated OAuth token, and is not collapsed into the terminal auth-down
path that lost every brief in that window. `Redis(_)` — a *non-retryable*
Redis failure (or a retryable one whose budget exhausted on a
non-persistence class) during probe orchestration (rare; surfaces the
underlying error string). The `ProbeError` → reject-code mapping is the
pure `probe_reject_reason_code`: `BinaryNotFound → SubstrateProbeUnrunnable`,
`Persistence → SubstratePersistenceDown`, every other variant →
`SubstrateAuthDown`.

## ProbeRunner

Strategy seam for the claude shell-out. The production path is the
internal `ClaudeCliProbeRunner` that invokes the host `claude` binary
with the canonical Haiku-4.5 ping argv. Tests substitute a stub via
`check_substrate_auth_with` so the orchestration branches (cache,
breaker, success-after-failure recovery) are exercisable without a
real binary on PATH.

#### Substrate-auth probe (behavior extension)

Every brief intake runs a substrate-auth probe BEFORE contract-anchor
validation. The probe is a stronger precondition: there is no point
validating anchors if the host `claude` CLI is not authenticated.
Without the probe, a brief dispatched against an expired Claude
Max OAuth token burns ~$0.85 of cache-read tokens and several minutes
of container wall-clock before the 401 surfaces and the FSM transitions
to terminal Failed (`brf_work_674_failed_verdict_emission` 2026-05-19
07:58:52 UTC).

The probe shells out to `claude auth status --json` — the CLI's own
OAuth-token status check — with a 10-second wall-clock timeout. It runs
no model inference, loads no project context (it is CWD-independent), and
costs nothing; it is healthy iff the command exits 0 and the JSON carries
`loggedIn: true`, auth-failed on `loggedIn: false`. Result is cached so a
burst of N parallel intakes only probes once.

Three Redis keys back the orchestration:

- `agentry:substrate:auth_probe_at` — UTC RFC3339 timestamp of the last
  successful probe. TTL 60s. While present, intake skips the probe.
- `agentry:substrate:auth_probe_failures` — counter incremented on each
  failure, DEL'd on first success. EXPIRE 60s per increment.
- `agentry:substrate:auth_down` — set when the counter reaches 3
  within the 60s window. TTL 60s. While present, ALL intakes reject
  immediately without re-probing; the breaker closes naturally when
  the TTL elapses and the next intake retries.

First successful probe clears the failure counter and the breaker
closes on the next intake. Auto-renewing the token is out of scope —
operators re-auth via `claude login` on the host.

A substrate-auth reject emits the same intake-reject triple every other
pre-mint gate emits: the `Failed` verdict on `agentry:verdicts`, the
`BriefRejected` trace event on the brief's per-brief stream, AND the
terminal `BriefStateRecord` with `Reason::IntakeRejected { kind }` written
to `agentry:brief:<id>:state`, where `kind` is the `probe_reject_reason_code`
of the `ProbeError` — `SubstrateAuthDown` for an auth-down / breaker /
generic-probe failure, `SubstrateProbeUnrunnable` for a missing `claude`
binary, or `SubstratePersistenceDown` for a retry-exhausted transient
Redis persistence-class failure. The
verdict alone is not sufficient — without the state record the
orphan-detector and `cleanup_brief_at` would accumulate substrate-auth
rejects as orphans, re-opening the leak #625 closed. The shared
`emit_intake_reject` helper in `daemon.rs` is the single write-side so
future intake gates cannot diverge from this contract.

`ProbeRunner` is the object-safe, async, thread-shareable seam every
substrate-auth probe implementation satisfies. It carries a single method:

- **`run`** — takes no arguments and performs the substrate-auth probe. On a
  healthy, authenticated host it reports success; on any failure it reports a
  `ProbeError` whose variant distinguishes the failure class (auth-down vs
  missing `claude` binary vs retry-exhausted persistence-class failure) so the
  caller can map it to the correct `probe_reject_reason_code`.

**Full gate chain entry point (`validate_intake_full`).** RFC v4 step 8
relocated the post-Accept gate-6 anchor-validation block from
`daemon::run` into a single helper that composes the full gate 1-6
chain end-to-end:

- Gates 1-5: substrate-auth probe, target_repo extraction,
  allowed_owners check, topology behavior-anchor-verifier presence,
  log-only behavior-anchor WARN. Run by the pre-existing
  `validate_intake` helper, unchanged.
- Gate 6: anchor-validation against materialized cfdb. For briefs
  carrying a contract, every assertion's anchor is resolved against
  the local cfdb keyspace + `specs/concepts/`. Any unresolved anchor
  emits a `Failed` verdict on `agentry:verdicts` and returns
  `Rejected`. A brief without a contract is a no-op for gate-6.

The helper short-circuits on the first failure and emits the
appropriate intake-reject side-effects (verdict + trace event +
terminal `:state` record) before returning `Rejected` — same emit
discipline as `validate_intake`. Infra errors propagate via `?`. The
helper STAYS `pub(crate)` per council CP-5 so its `&mut
ConnectionManager` does not leak through a spec-anchored `pub`
signature; the surface is described in prose here rather than a
graph-specs-tracked H2.

#### Premise re-execution (grounded-fact accountability at intake)

This gate is the **load-bearing re-execution home** for the accountability
spine (`brief_contract.md ## Assertion`, `#### Grounded-fact accountability`;
RFC §0/§16). Gate-6 already re-resolves a brief's *post-condition* assertion
anchors against the materialized cfdb snapshot — this is exactly "the daemon
re-runs the query and compares, no human reads." The spine widens it to also
re-execute *premise*-scoped assertions (the Captain's discovery facts the verbs
were derived from), against the brief's **base-SHA** snapshot rather than a
head-SHA. The mechanism is unchanged — the same `anchor_resolver` over the same
`ResolverContext` built from the same `(slug, sha)` snapshot the gate already
materializes — only the scope and the SHA differ.

This is why the re-execution belongs HERE and **not** in the captain-side
`run_verb_freshness_gate` (`captain_freshness.md`): that gate probes the *issue
body* via forge-HTTP before submit and is contractually fail-open / advisory; it
remains an optional pre-submit early-warning mirror, never the barrier. The
daemon gate runs against the local SHA-pinned snapshot a non-Claude or remote
Captain cannot bypass — the property that makes accountability brand-agnostic.

The outcome obeys the determinism boundary (`anchor_resolver.md
#### Grounded-fact re-execution`): a premise that resolves `FactAbsent` over the
valid base snapshot rejects the brief via the existing intake-reject triple
(`rework_needed`, kind `stale-or-fabricated-fact`) — an approximative,
ungrounded brief is undispatchable *by construction*, so "the Captain acting as
coder by guessing the code" has no slot. A `ToolUnavailable` outcome is bounded
-retried then fail-open `Skipped`, mirroring this context's existing fail-open
discipline for transient substrate errors (`## ProbeError`,
`SubstratePersistenceDown`) — a down cfdb must never become a dispatch outage.
A contract carrying no premise assertions is a no-op for this widening, exactly
as a contract-less brief is a no-op for gate-6.

## IntakePort

Port abstraction for the five Redis-shaped operations the intake
validators (`validate_intake` + `validate_intake_full`) perform:
substrate-auth probe, intake-reject triple emission, brief-rejected
typed wrapper, team-topology fetch, and single-role resolution
(`fetch_role`, keyed on `(name, version)`) — the last resolving each
topology role's `AgentRole.verified_anchor_kinds` for the
`TopologyMissingVerifier` anchor-coverage gate without taking a raw
`&mut ConnectionManager`. Closes RFC v4 council CP-5's
deferred port-purity concern (#1041): the validator signatures no
longer take `&mut ConnectionManager` directly — the production
composition root (`daemon::run`'s intake loop) constructs a
[`RedisIntakeAdapter`](#redisintakeadapter) per iteration and threads
it through.

Lives at `crates/orchestrator-runtime/src/intake_validation.rs`
alongside the validators it serves (one-file change keeps the
port + adapter + consumer co-located until a future slice grows
intake-validation into its own module tree).

Distinct from `lifecycle_ports.rs ## TraceWriter` /
`## TraceReader` / `## EventSource` / `## StateProjector` — those
own the per-brief lifecycle FSM's I/O surface; `IntakePort` owns
the pre-FSM-spawn intake gate chain's I/O surface. The two contexts
share `ConnectionManager` at the composition root but route through
disjoint port abstractions thereafter.

## RedisIntakeAdapter

Production [`IntakePort`](#intakeport) adapter. Wraps a Redis
`ConnectionManager` and delegates each method to the established
free-fn helpers: `auth_probe::check_substrate_auth`,
`intake_validation::emit_intake_reject`, `intake_validation::emit_brief_rejected`,
`redis_io::fetch_team`. Owns its `ConnectionManager` by-value — a
cheap clone of the Arc-multiplexed daemon connection, mirroring the
CP-8 `RedisTraceWriter` pattern (one owned construction per
iteration, no `Arc<Mutex<>>` needed).

## ValidateIntakeFull

Unified intake-validation gate chain. Composes `validate_intake` (gates 1-5) with post-Accept gate-6 anchor-validation. Returns `Accept` only when all 6 gates pass; on any failure returns `Rejected` after emitting the corresponding intake-reject side-effects via [`IntakePort`](#intakeport).

Gates: (1) Behavior-anchor WARN; (1b) acceptance-command syntax; (2) Substrate-auth probe; (3) target_repo extraction; (4) allowed_owners; (5) topology behavior-anchor-verifier presence; (6) contract anchor materialization.

Gate 1b — acceptance-command syntax (`check_acceptance_command_syntax`). When a brief carries a per-brief `payload.acceptance` override, it is syntax-checked as a shell command (`sh -n`, parse-only, no exec) BEFORE the network probes. A malformed override (e.g. an unbalanced quote) would otherwise reach `reviewer-mechanical`'s `sh -c "$acceptance"` and fail with a shell syntax error on every rework iteration — the command lives in the brief payload, not the coder's diff, so no coder rework can fix it and the brief grinds to `budget_exhausted` with the cause hidden behind a generic `acceptance_failed` (#1626). Rejecting it at intake fails fast with the real reason (`malformed_acceptance_command`). Only the per-brief override is checked; the profile's `acceptance.default` is operator config validated at profile authoring. Fail-open when `sh` is unavailable. `sh -n` checks syntax only, never command existence, so a well-formed `cargo …` line still passes where cargo is absent.

`pub(crate)` to keep `&mut ConnectionManager` out of a spec-anchored pub signature. Production [`IntakePort`](#intakeport) is the [`RedisIntakeAdapter`](#redisintakeadapter).
