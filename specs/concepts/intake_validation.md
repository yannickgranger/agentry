# Intake validation

The bounded context that owns *the brief-level checks the daemon runs
between accepting a brief off Redis and dispatching it to a team*. Today
the surface is the contract validator (`validate_brief_contract` /
`validate_brief_contract_for_target`) and the per-target_repo extraction
helper that populates the cfdb keyspace + specs cache the contract
validator looks up against.

The contract validator iterates a brief's assertion anchors and resolves
each against a `ResolverContext` (see `anchor_resolver.md`). Before F1c
the daemon assumed every cfdb keyspace had been pre-extracted out of
band; with `ensure_target_extracted` the daemon can populate a fresh
target_repo's keyspace on first intake and serve subsequent briefs from
cache.

## EnsureExtractedRequest

Inputs to `ensure_target_extracted`. Carries the `target_repo` slug
source string (sanitized to a filesystem-safe slug at call time), the
brief's `head_sha` (used as the cache marker — re-extraction triggers
when the marker is absent or differs), the `clone_url` (derived by the
daemon from the brief at call time, never stored in config), and the
`work_root` under which `<work_root>/cfdb/<slug>` and
`<work_root>/specs/<slug>` live. F1c.tight (future) will extend the
shape to support explicit-sha checkout via `git fetch + git checkout`;
V1 ships with default-branch-HEAD semantics for the underlying
shallow clone.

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
gate. After emitting the Failed verdict and the BriefRejected trace event, the daemon writes a terminal `BriefStateRecord` with `Reason::IntakeRejected { kind }` to the brief's `:state` key — this makes the orphan-detector and `cleanup_brief_at` treat intake-reject uniformly with FSM-terminal failures (closes the orphan accumulation source that #625 did not cover).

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
terminal `BriefStateRecord` with `Reason::IntakeRejected { kind:
"SubstrateAuthDown" }` written to `agentry:brief:<id>:state`. The
verdict alone is not sufficient — without the state record the
orphan-detector and `cleanup_brief_at` would accumulate substrate-auth
rejects as orphans, re-opening the leak #625 closed. The shared
`emit_intake_reject` helper in `daemon.rs` is the single write-side so
future intake gates cannot diverge from this contract.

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
`AuthFailed { status, message }` — the probe returned `is_error=true`
and a 4xx auth status (401 / 403). `Redis(_)` — a Redis hiccup during
probe orchestration (rare; surfaces the underlying error string).

## ProbeRunner

Strategy seam for the claude shell-out. The production path is the
internal `ClaudeCliProbeRunner` that invokes the host `claude` binary
with the canonical Haiku-4.5 ping argv. Tests substitute a stub via
`check_substrate_auth_with` so the orchestration branches (cache,
breaker, success-after-failure recovery) are exercisable without a
real binary on PATH.

## EnsureExtractedOutcome

The outcome of `ensure_target_extracted`. `CacheHit` means the
`<slug>.head_sha` marker matched the requested sha and no extraction
was needed. `Extracted { items }` means a fresh shallow clone + cfdb
extract + specs copy succeeded; `items` is best-effort node count read
back from the keyspace JSON (`0` is non-fatal when parsing fails — the
keyspace exists, only reporting did not). `Failed { reason }` carries a
human-readable cause when any step in the pipeline (tempdir, git
clone, cfdb spawn / extract, specs copy, marker write) fails — the
daemon treats it as an intake failure but does not crash. Operators
invalidate the cache by removing the `<slug>.head_sha` marker; the next
call re-extracts.
