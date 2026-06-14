# ra-query

The bounded context that owns the *canonical binary invocation contract* for
the `ra-query` static-analysis tool. This spec owns three things:

1. The binary invocation contract — how the `ra-query` subprocess is spawned,
   how errors are classified, and how the degrade-open policy is expressed.
2. The version-pin file `.cfdb/ra-query.rev` — the single source of truth for
   which `ra-query` SHA every consumer uses (introduced in #925 R3 / #1103).
3. The canonical Rust helper module `coder_precommit::ra_query` — the
   one place in the codebase that calls `Command::new("ra-query")`.

All production consumers (`auditor_claude_runner`, `precommit_gate` callers,
`dead_pub_check`, `quality-fast`) route through this module. Adding a new
ra-query rule means adding a `RaQueryClient::capture` call, not re-inventing
process spawning.

#### Distinct from

- `reviewer_fence.md ## FenceKind` — owns the deterministic FENCE semantics:
  five `FenceKind` variants with `Threshold`-shaped comparisons that gate the
  reviewer verdict. `ra_query.md` owns the invocation machinery that feeds
  those fences, not the policy.
- `precommit_callers_gate.md ## NewPubItem` — owns the orphan-pub gate policy
  (GateDecision, degrade-open on missing binary). `ra_query.md`
  owns the `callers` subcommand invocation the gate delegates to.
- `docs/ra-query-integration.md` — the R1 inventory of production consumers.
  `ra_query.md` is the spec that R1's "spec home TBD" resolved to.

## RaQueryClient

Zero-sized marker struct. No per-instance state — `ra-query` is invoked
fresh on every call. Associated functions:

- `is_available() -> bool` — probes the binary with `ra-query --version`
  (exit-code check). Callers use this before performing work that would
  otherwise degrade-open on `BinaryMissing`. Mirrors the old per-binary
  `which_on_path("ra-query")` pattern, now in one place.
- `capture(sub: RaQuerySubcommand, args: &[&str]) -> RaQueryOutcome<serde_json::Value>` —
  spawns `ra-query <subcommand> <args…>`, captures stdout, parses as JSON.
  Returns the rich `RaQueryOutcome` enum; the caller never needs to inspect
  `io::Error` kinds directly.
- `callers_batch_counts(positions, workspace)` — ONE batched `callers`
  invocation over the resolvable positions, returning per-position
  caller counts in input order. Empty input short-circuits without
  spawning. Used by the local-binary (toolchain-bearing) path.
- `callers_batch_counts_via_sidecar(positions, workspace, sidecar_url)` —
  per-position MCP `tools/call` over HTTP to the per-brief ra-query sidecar.
  Semantics mirror `callers_batch_counts`: empty input short-circuits; first-
  call connect/timeout error → `BinaryMissing` (degrade-open); per-position
  HTTP or parse errors after the first call absorb to `Some(1)` ("has callers",
  per precommit_callers_gate.md #### Dead-pub-check binary IPC contract).
  Used by the coder path — the toolchain-free coder has no local `ra-query`
  binary (`RaQueryClient::is_available()` is always-false in the coder).
- `parse_batch_callers(value, query_count)` / `callers_count_from_result(value)`
  — the parse layer below it, separately callable so consumers that
  already hold a response (the reviewer fence / pre-pass swap) reuse the
  identical mapping.

This module owns the **canonical batch-callers parse**: the mapping
from a batched `Callers` response (JSON array in input order for
multi-position, bare `CallersResult` object for single-position — see
`## RaQuerySubcommand`) back to per-position caller counts, including the
result-count-equals-query-count validation (a mismatch is a malformed
response, never a silent zip). Consumers of batched `callers` resolve
through this helper; re-implementing the array / bare-object parse at a
call site is a duplication defect.

Callers: `auditor_claude_runner` (unwraps, complexity, pub-surface, callers,
orphan-pub stages), `agentry_role_runtime::precommit_gate::run_ra_query` (reviewer fence + pre-pass),
`dead_pub_check` (callers gate, batched — local-binary or sidecar path per
`sidecar_url` field in IPC stdin), `coder_claude_runner` (pre-commit
callers gate, batched resolve via sidecar — #2042), `quality-fast` (pub-surface
per crate).

## RaQuerySubcommand

Enum of the subcommands the helper invokes. Each variant maps to a CLI arg
string via a small `as_str()` impl:

- `Callers` → `"callers"` — caller-graph query; used by `CallersZero` fence
  and orphan-pub gates. Accepts one or more `file:line:col` positions in a
  single invocation. Single-position output is a bare `CallersResult` object
  (`{"callers": [...], ...}`). Multi-position output is a JSON array of
  `CallersResult` objects, one per input position, in input order. Consumers
  match results to queried items by input order; origin cross-checking is
  permitted as a defensive check but order is the contract. Items with
  unresolved column (`col == 0`) must be excluded from the batch; the
  response zip aligns with the filtered-resolvable slice.
- `Unwraps` → `"unwraps"` — unwrap/expect site enumeration; used by `Unwraps`
  fence and auditor unwraps stage.
- `Complexity` → `"complexity"` — per-function cognitive complexity; used by
  `Complexity` fence and auditor complexity stage.
- `Clones` → `"clones"` — clone-call enumeration; used by `ClonesInLoop` and
  `CloneProd` fences.
- `PubSurface` → `"pub-surface"` — workspace pub-item surface listing; used
  by auditor pub-surface stage and quality-fast per-crate check.
- `CrateHealth` → `"crate-health"` — reserved for future auditor health stage.

Variant names match the `FenceKind` names in `reviewer_fence.md ## FenceKind`
where applicable (Callers → CallersZero, Unwraps, Complexity, Clones →
ClonesInLoop/CloneProd), making the mapping between fence policy and
subcommand explicit.

## RaQueryOutcome

Rich result enum replacing the old per-binary `Option<Value>` returns, which
conflated three distinct failure modes into a single `None`. Each variant is
unambiguous:

- `Ok(T)` — the subprocess exited zero and stdout parsed as valid JSON of
  type `T`.
- `BinaryMissing` — `io::ErrorKind::NotFound` on spawn; the binary is absent
  from PATH. Callers degrade-open (skip the gate, emit a skipped event) rather
  than fail the pipeline.
- `ProcessFailed { stderr: String }` — the subprocess exited non-zero; stderr
  is captured for the caller to surface as a reason string.
- `MalformedJson { detail: String }` — the subprocess exited zero but stdout
  did not parse as JSON; `detail` is the serde_json error message.

Callers that previously pattern-matched `Some(v)` / `None` now
match `Ok(v)` / `BinaryMissing | ProcessFailed { .. } | MalformedJson { .. }`.

#### RaQueryUnavailable

When a gate operator sees `RaQueryOutcome::BinaryMissing`, the correct
response is to short-circuit the gate as "skipped" (emit a skipped event)
rather than emitting a failure finding. The rationale: `ra-query` is
bind-mounted into role containers by the substrate; its absence signals a
substrate hiccup (binary not yet installed, PATH misconfigured), not a code
quality failure.

Only `BinaryMissing` triggers degrade-open. `ProcessFailed` and
`MalformedJson` do NOT trigger degrade-open because they indicate the binary
was found and launched but behaved incorrectly — a condition that warrants a
warning or per-item absorption, not silent skipping. Silently skipping on
`ProcessFailed` would mask real defects in the ra-query binary or its input.

Expected caller response on `BinaryMissing`: emit a `ra-query-unavailable`
skipped event (or equivalent log line) and return early from the gate without
producing blocker findings.

## CoverageMetric

The `quality-fast ra-query-coverage` subcommand emits a JSON summary of
how many workspace rules are covered by ra-query consumers. Queryable as:

```
quality-fast ra-query-coverage
```

Output shape (stdout, exit 0 on success):

```json
{"total_rules": N, "ra_query_consumers": K}
```

- `total_rules` — count of `.cfdb/queries/*.cypher` files plus the number
  of `FenceKind` variants declared under the `FenceKind` heading in
  `specs/concepts/reviewer_fence.md`. The two summands represent the
  deterministic cfdb ban rules and the ra-query fence policy rules respectively.
- `ra_query_consumers` — count of distinct workspace `Item` qnames that
  call either of the two canonical `RaQueryClient` entry points:
  `coder_precommit::ra_query::RaQueryClient::capture` or
  `coder_precommit::ra_query::RaQueryClient::is_available`.
  The cfdb filter matches the **fully-qualified callee path** (`callee_path IN
  ["coder_precommit::ra_query::RaQueryClient::capture",
  "coder_precommit::ra_query::RaQueryClient::is_available"]`).
  Filtering by short name (`'capture'` / `'is_available'`) was the v1 bug
  (reverted in #1118): it produced false-positive consumer counts from any
  unrelated method of the same name. The FQ-path filter is the invariant.
- The ratio `ra_query_consumers / total_rules` is computable downstream but
  is intentionally not pre-computed here — consumers decide the threshold.
- Exit 0 on successful emission, including when `ra_query_consumers` is 0
  (workspace has no callers matching the FQ filter, e.g. cfdb DB not yet
  extracted). Exit non-zero only on cfdb-query failure.

R5+ slices may add a CI assertion that `ra_query_consumers` monotonically
increases — that is out of scope for R4 (delivered in PR #1105, R4 v2 of
EPIC #925).

#### Operational invariants

- INV-ra_query-sole-production-entry: **`coder_precommit::ra_query::RaQueryClient` is the SOLE production caller of `Command::new("ra-query")`.** Per H1: this module is the one place in the codebase that spawns ra-query; all consumers (auditor_claude_runner, precommit_gate callers, dead_pub_check, quality-fast) route through `RaQueryClient::capture`. Adding a new ra-query rule means adding a `RaQueryClient::capture` call, not re-inventing process spawning.
  [enforced-by: prose-only — every `Command::new("ra-query")` in the workspace lives inside `crates/coder-precommit/src/ra_query.rs`; behavioural coverage in ra-query subprocess integration tests; retire-when: arch-ban-ra-query-spawn-outside-helper — when a cypher rule can detect `Command::new("ra-query")` call sites outside the helper module, promote]

- INV-ra_query-degrade-open: **Missing or failing `ra-query` binary degrades the consumer to a no-op skip, never a hard block.** Per ## RaQueryClient + consumer behaviour: a substrate hiccup (missing binary, exec failure, timeout) does not strand the consumer. The skip is observable via a typed `RaQueryOutcome` variant; consumers route the skip into their own degrade-open policy.
  [enforced-by: prose-only — RaQueryOutcome enum variants encode the degrade-open semantics; consumer code matches on the variant; behavioural coverage in ra-query missing-binary tests; retire-when: never — degrade-open is doctrine to keep ra-query optional]
