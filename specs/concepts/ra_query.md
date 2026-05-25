# ra-query

The bounded context that owns the *canonical binary invocation contract* for
the `ra-query` static-analysis tool. This spec owns three things:

1. The binary invocation contract — how the `ra-query` subprocess is spawned,
   how errors are classified, and how the degrade-open policy is expressed.
2. The version-pin file `.cfdb/ra-query.rev` — the single source of truth for
   which `ra-query` SHA every consumer uses (introduced in #925 R3 / #1103).
3. The canonical Rust helper module `agentry_role_runtime::ra_query` — the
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
  (GateDecision, allowlist, degrade-open on missing binary). `ra_query.md`
  owns the `callers` subcommand invocation the gate delegates to.
- `docs/ra-query-integration.md` — the R1 inventory of production consumers.
  `ra_query.md` is the spec that R1's "spec home TBD" resolved to.

## RaQueryClient

Zero-sized marker struct. No per-instance state — `ra-query` is invoked
fresh on every call. Two associated functions:

- `is_available() -> bool` — probes the binary with `ra-query --version`
  (exit-code check). Callers use this before performing work that would
  otherwise degrade-open on `BinaryMissing`. Mirrors the old per-binary
  `which_on_path("ra-query")` pattern, now in one place.
- `capture(sub: RaQuerySubcommand, args: &[&str]) -> RaQueryOutcome<serde_json::Value>` —
  spawns `ra-query <subcommand> <args…>`, captures stdout, parses as JSON.
  Returns the rich `RaQueryOutcome` enum; the caller never needs to inspect
  `io::Error` kinds directly.

Callers: `auditor_claude_runner` (unwraps, complexity, pub-surface, callers,
orphan-pub stages), `lib.rs::run_ra_query` (reviewer fence + pre-pass),
`dead_pub_check` (callers gate), `quality-fast` (pub-surface per crate).

## RaQuerySubcommand

Enum of the subcommands the helper invokes. Each variant maps to a CLI arg
string via a small `as_str()` impl:

- `Callers` → `"callers"` — caller-graph query; used by `CallersZero` fence
  and orphan-pub gates.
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

Struct that records the ra-query adoption state of the workspace at a point in
time. Two fields:

- `total_rules` — count of pre-commit/reviewer rules in the workspace: the
  number of `.cfdb/queries/*.cypher` files plus the number of `FenceKind`
  variants documented in `specs/concepts/reviewer_fence.md ## FenceKind`.
  This is the denominator of adoption: how many rules *could* use ra-query.
- `ra_query_consumers` — count of distinct `file:line` call sites that invoke
  `RaQueryClient::capture` or `RaQueryClient::is_available`, as reported by
  cfdb. This is the numerator: how many rules *do* use the canonical helper.

The ratio `ra_query_consumers / total_rules` is computable by the caller but
not pre-computed here; consumers wanting a per-PR delta should record both
fields separately across runs.

Queryable via `quality-fast ra-query-coverage`, which emits JSON to stdout:

```json
{"total_rules": <u32>, "ra_query_consumers": <u32>}
```

The command exits 0 on successful metric emission (including when
`ra_query_consumers` is 0) and exits non-zero only on a cfdb query failure.
The detection mechanism is cfdb (not grep): the subcommand reads `CFDB_DB_DIR`
and invokes `cfdb query --db $CFDB_DB_DIR --keyspace agentry` with a Cypher
query that counts `:CallSite` nodes matching `capture` / `is_available`.
`CFDB_DB_DIR` must be set to a pre-extracted keyspace directory (e.g., the
one produced by `bash scripts/arch-check.sh`).

R5+ slices of #925 may add a CI assertion that `ra_query_consumers` increases
monotonically across merges — that ratchet is out of scope for R4 (#1105,
this slice).

Introduced by #925 R4 / #1105.
