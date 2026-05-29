# Captain freshness

The `captain freshness` subcommand probes refs cited in a forge issue
body against `target_repo@base_branch` to catch drift between issue
filing and brief authoring. It runs two probe classes: the **file:line
probe** parses `crates?/<path>.<ext>[:N]` refs out of the issue body and
GETs the forge contents endpoint for each, catching file-moves and
line-shifts; the **pub-name probe** parses backtick-quoted CamelCase /
snake_case identifiers and looks each up in a pre-populated cfdb cache
(from `captain ground --target-repo`), catching type/function
relocations across crates that the file:line probe misses. The
subcommand prints a tab-separated classification table to stdout and emits a structured `tracing::info!` summary event. Exit code is 0 when every ref classifies clean
and 1 when any ref is `MISSING`, `LINE_OUT_OF_RANGE`, or `RENAMED`.

The per-ref classification is factored out of the run loop so the
line-count comparison path is independently unit-testable without an
HTTP mock: the pure comparison lives in `classify_against_content`, and
the HTTP-fronted wrapper in `classify_ref` delegates to it.

## RefStatus

The classification verdict for a single ref. Four variants:
`Ok` (the path exists and any cited `:N` line is within range),
`Missing` (the forge returned HTTP 404 for the contents endpoint, or
the pub-name probe found no matching cfdb qname),
`OutOfRange { actual_lines }` (the path exists but the cited line
exceeds the file's line count), and
`Renamed { name, expected_file, actual_file }` (the pub-name probe
found a matching cfdb qname but its recorded file does not equal the
path cited near the backtick-quoted identifier in the issue body).
Variant names mirror the operator-facing stdout column values
(`OK` / `MISSING` / `LINE_OUT_OF_RANGE` / `RENAMED`) so the caller's
print loop stays readable. Public because integration tests under
`tests/` need to construct and match it directly — `pub(crate)` would
not be visible across the crate boundary, and inline `#[cfg(test)]`
modules in `src/` are banned by
`arch-ban-inline-cfg-test-in-src.cypher`.

The `Renamed` verdict catches type/function relocations across crates
that the file:line probe misses (the cited path still exists, the
file:line probe stays clean, but the actual definition has moved). The
pub-name probe is gated on a pre-populated cfdb cache from `captain
ground --target-repo` — without it, the probe is skipped with a structured `tracing::warn!` event, not an error, so the file:line probe still runs. The probe
queries the unified SHA-keyed `materialize()` root at
`<cache_root>/<slug>/<commit_sha>/cfdb/` with keyspace `<slug>` — the
single `(slug, commit_sha)` identity shared with the daemon's intake
materializer. There is exactly one cfdb cache identity per
`(slug, commit_sha)`; the former `<slug>-<rev>` rev-keyed directory
and its `"ground"` keyspace have been superseded by this layout.

## CfdbRow

One row of the `cfdb query` projection the pub-name probe consumes: a
`qname` (the fully-qualified item name cfdb stores) and a `file` (the
path cfdb recorded the item at). Pure data carrier with no I/O —
`probe_pub_name` shells out to `cfdb query`, parses the JSON `rows`
array, lifts the first row into a `CfdbRow`, and hands it to the pure
classification helper. `pub` so unit tests can build fixtures without
spinning up a cfdb subprocess.

#### RunFreshnessProtocol

The orchestration algorithm executed by `run_freshness`. Fetch order is
fixed: `fetch_issue_body` runs first to obtain the raw issue text,
`fetch_branch_sha` runs second to resolve the base-branch HEAD commit
SHA, then the ref-probe loop iterates over every ref extracted from the
issue body. Within the loop each ref is dispatched to either the
file:line probe (`probe_file_refs`) or the pub-name probe
(`probe_pub_name_refs` → `probe_pub_name`), depending on whether the
ref is a path token or a backtick-quoted identifier.

Verdict-precedence rule: the subcommand exits 0 only when every ref
classifies as `RefStatus::Ok`. A single `Missing`, `OutOfRange`, or
`Renamed` verdict anywhere in the loop causes the subcommand to exit 1.
The exit code is set after the full loop completes — all refs are
probed regardless of intermediate failures so the caller receives a
complete classification table, not a short-circuit partial result.

The separation between `probe_file_refs` and `probe_pub_name_refs`
keeps the HTTP-backed path and the cfdb-backed path independently
testable: `classify_pub_name_against_row` and `classify_against_content`
are pure comparison helpers with no I/O; the HTTP/subprocess calls are
confined to `fetch_issue_body`, `fetch_branch_sha`, and the probe
dispatch fns.

#### CfdbCacheResolution

The rule governing how `resolve_cfdb_dir` locates the cfdb cache that
`probe_pub_name` consults. The lookup path is:

```
<cache_root>/<slug>/<commit_sha>/cfdb/
```

with keyspace `<slug>`, where `commit_sha` is the value returned by
`fetch_branch_sha` for the brief's `base_branch`. This is the same
`(slug, commit_sha)` identity used by the daemon's intake materializer
(per the SHA-keyed `materialize()` root described in `## RefStatus`
lines 46–51 above).

If the resolved path does not exist on disk, `resolve_cfdb_dir` returns
`None`; `probe_pub_name` then skips the pub-name probe with a stderr
note and returns no verdict for that ref class. The file:line probe
(`probe_file_refs`) is unaffected and still runs — a missing cfdb cache
degrades coverage but does not abort the freshness check.

Distinct from the former `<slug>-<rev>` rev-keyed directory with
`"ground"` keyspace: that layout has been superseded. Any caller
constructing a cache path must use the `<cache_root>/<slug>/<commit_sha>/cfdb/`
form; the legacy form is not consulted as a fallback.
