# ra-query integration in agentry

## Status

This document tracks EPIC #925 sub-slice progress. It is inventory-only as of
merge: a catalogue of every production ra-query consumer so that subsequent
slices (R2 helper consolidation, R3 version pin, R4 coverage metric) reason
from a known, verified surface rather than discovery-by-impression.

## Spec ownership

`specs/concepts/reviewer_fence.md` is the **owning bounded context** for
ra-query semantics. It defines the five `FenceKind` variants
(`ClonesInLoop`, `CloneProd`, `Complexity`, `Unwraps`, `CallersZero`),
each mapping to a named ra-query subcommand, and the `RaQueryPrePass` struct
representing the informational pre-pass run by the reviewer-claude container.

The ownership claim is made explicit at `specs/concepts/brief_contract.md:88`:

> "Distinct from `reviewer_fence` — that context owns ra-query-consulting
> static-analysis fences with `Threshold`-shaped comparisons (numeric counts
> or severity ladders)."

`specs/concepts/precommit_callers_gate.md` is a **sibling-but-distinct**
bounded context: it consumes `ra-query callers` for the orphan-pub gate but
does not define fence semantics. The following spec files contain passing
mentions of ra-query without owning any semantics:
`allowed_tools.md`, `brief_contract.md`, `brief_lifecycle.md`,
`preflight_criterion.md`, `registry.md`.

## Production callers

| file path | role | ra-query subcommands used | helper status |
|-----------|------|---------------------------|---------------|
| `crates/agentry-role-runtime/src/bin/auditor_claude_runner.rs` | auditor-claude-agentry role | `unwraps`, `complexity`, `pub-surface`, `callers`, orphan-pub | local fn `ra_query_capture(args: &[&str]) -> Option<Value>` at line 694 |
| `crates/agentry-role-runtime/src/bin/coder_claude_runner.rs` | coder-claude-agentry role | via `precommit_gate` | delegates to crate lib |
| `crates/agentry-role-runtime/src/precommit_gate.rs` | precommit_callers_gate impl | `callers` | local invocation |
| `crates/coder-precommit/src/bin/dead_pub_check.rs` | standalone binary form | `callers` | local invocation |
| `crates/quality-fast/src/main.rs` | quality-mech | `pub-surface` (per changed crate) | local invocation |
| `crates/orchestrator-dashboard/src/routes/views.rs` | dashboard | ra-query referenced as MCP-server example in role-creation form placeholder | not an invoker; no event consumption |

## Seed-mount sites

| seed file | host path | container path |
|-----------|-----------|----------------|
| `seed/roles/auditor-claude-agentry-v1.json` | `${HOME}/.local/bin/ra-query` | `/usr/local/bin/ra-query` |
| `seed/roles/coder-claude-agentry-v1.json` | `${HOME}/.local/bin/ra-query` | `/usr/local/bin/ra-query` |
| `seed/roles/reviewer-claude-agentry-v1.json` | `${HOME}/.local/bin/ra-query` | `/usr/local/bin/ra-query` |

## Helper module status

`ra_query_capture` is duplicated per-binary today: the auditor runner carries
its own local copy, the coder runner delegates to `precommit_gate`, and
`dead_pub_check` + `quality-fast` each have their own local invocation path.
There is no canonical shared module. R2 of #925 will consolidate these into a
single `agentry_role_runtime::ra_query` module; the spec home for that module
is TBD between extending `reviewer_fence.md` and introducing a new
`specs/concepts/ra_query.md`.

## Version-pin status

`.cfdb/ra-query.rev` does **not** exist. The `justfile` `ra-query-binary`
recipe cargo-installs with `--rev 2200414` hard-coded directly in the recipe
body, rather than reading from a tracked rev file the way `.cfdb/cfdb.rev`
and `.cfdb/graph-specs.rev` do for their respective tools. This means the
ra-query revision is not separately auditable or CI-verified as a first-class
pin. R3 of #925 (#1103) introduces `.cfdb/ra-query.rev` and CI verification
to bring ra-query in line with the existing cfdb / graph-specs pin pattern.

## Coverage metric status

`quality-fast ra-query-coverage` is now available (shipped in #925 R4 / PR #1105).
It exits 0 and emits JSON to stdout:

```json
{"total_rules": <u32>, "ra_query_consumers": <u32>}
```

`total_rules` is the count of `.cfdb/queries/*.cypher` files plus the count of
`FenceKind` variants in `specs/concepts/reviewer_fence.md ## FenceKind`.
`ra_query_consumers` is the count of distinct `file:line` call sites invoking
`RaQueryClient::capture` or `RaQueryClient::is_available` per cfdb.

Usage example (requires `CFDB_DB_DIR` to point at a pre-extracted cfdb
keyspace; `bash scripts/arch-check.sh` extracts one at
`CFDB_DB_DIR`-or-default):

```sh
export CFDB_DB_DIR=/tmp/agentry-cfdb-db-local
quality-fast ra-query-coverage
# {"total_rules":33,"ra_query_consumers":4}
```

The command exits 0 even when `ra_query_consumers` is 0 (zero adoption is a
valid state). Non-zero exit indicates a cfdb query failure, not low coverage.
The spec for the `CoverageMetric` type lives at
`specs/concepts/ra_query.md ## CoverageMetric`.

## Sub-slice tracking

- [#1102](../../issues/1102) — R1: this inventory doc (current PR)
- [#1103](../../issues/1103) — R3: version-pin file + CI verification
- R2 (helper consolidation) and R4 (coverage metric) issues will be filed
  once R1 and R3 have landed.
