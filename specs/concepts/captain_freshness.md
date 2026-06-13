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

#### Relationship to grounded-fact accountability (advisory mirror, not the barrier)

This gate is a **captain-side pre-submit early-warning**, not the
accountability barrier. It probes the *issue body* via forge-HTTP against a
remote `target_repo@base_branch` *before* the brief is submitted, and is
contractually fail-open (`## VerbFreshnessOutcome`): a config gap or transient
forge outage yields `Skipped`, never a block. That makes it a convenience —
catch obvious drift before burning a dispatch — but it cannot be the
load-bearing check, because a remote or non-Claude Captain can bypass it and a
fail-open probe passes ungrounded briefs.

The accountability spine (`brief_contract.md ## Assertion`,
`#### Grounded-fact accountability`; RFC §0/§16) places the load-bearing
re-execution at **daemon intake gate-6** (`intake_validation.md
#### Premise re-execution`, `anchor_resolver.md`): the daemon re-runs every
premise assertion's typed query against the local SHA-pinned snapshot and
rejects on `FactAbsent`. This gate MAY mirror that comparison as an advisory
pre-flight, but the barrier is the daemon's. Distinct, too, in unit: this gate's
`## Verb` is a *transformation operation* parsed from the body; an
`Assertion` is a verifiable *fact* — the premise-assertion mechanism supersedes
this ref/verb-drift probe as the accountability check, not the reverse.

#### Dispatch-time contract-anchor resolution

A second advisory pre-flight, distinct in *unit* from the verb/ref drift probe
above: it resolves the brief's **contract assertion anchors** (the `Assertion`
concept in `brief_contract.md`) before submit, via the SAME canonical resolver
the daemon's intake gate calls (`anchor_resolver.md`'s `AnchorResolution` outcome
— there is no parallel heading-match predicate; the split-brain fence forbids a
second matcher, so the dispatch gate reuses `resolve_assertion` rather than
re-implementing the section match). The two anchor families resolve with
different authority, matching the daemon's own asymmetry:

- **`spec_concept` anchors fail CLOSED.** They resolve deterministically from the
  working-tree `specs/concepts/` snapshot — no daemon materialization needed — so
  a section that matches no heading verbatim is a *certain* author slip (a
  truncated or moved heading), not a transient. `captain dispatch` (and
  `--dry-run`) exits non-zero, naming the unresolved anchor id and the nearest
  heading found in the file as a suggestion, before anything is submitted. The
  nearest-heading suggestion is a diagnostic heuristic only — it is NOT a second
  match predicate and never widens what `resolve_assertion` accepts.
- **`cfdb` anchors fail OPEN.** They need the daemon's SHA-pinned cfdb snapshot
  (the `ResolverContext` in `anchor_resolver.md`), which the captain has no local
  equivalent of; a captain-side miss is therefore inconclusive and yields a skip,
  mirroring the fail-open rule the verb probe follows above.

The barrier remains daemon intake gate-6 (`intake_validation.md`'s premise
re-execution); this gate only spares the author a submit→materialize→reject
round-trip when the slip is a deterministic `spec_concept` heading mismatch.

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

## VerbKind

The five verb kinds recognised by the dispatch-time verb-freshness
parser. Variants mirror the operator-facing verb tokens
(`CREATE` / `DELETE` / `REPLACE` / `UPDATE` / `MOVE`) so the printed
diagnostic line and the parsed identifier stay readable side-by-side.
`pub` so unit tests can construct [`Verb`](#verb) fixtures without
re-parsing — `pub(crate)` is not visible across the crate boundary,
and inline `#[cfg(test)]` modules in `src/` are banned by
`arch-ban-inline-cfg-test-in-src.cypher`.

## Verb

One structured verb parsed from an `issue_body` line. Carries the
[`VerbKind`](#verbkind), the path token (a `crates?/...` ref the verb
operates on), an optional line suffix (`:N`), an optional `dst` path
(populated for `MOVE <src> -> <dst>` verbs only), and the trailing
description text after the path. `pub` so unit tests under `tests/`
can construct fixtures.

## StaleVerb

The diagnostic carrier for one pre-applied verb. Holds the original
verb line as it appeared in the issue body plus a `reason` string
explaining which check classified it pre-applied (`"file already
exists at HEAD"`, `"file absent at HEAD"`, `"description substring
already present in file"`, etc.). `pub` because `cmd_dispatch` formats
a list of `StaleVerb`s into its stderr rejection line, and integration
tests under `tests/` need to construct/match the value.

## VerbFileState

The forge probe result for one verb's target file: `Present(content)`
when the contents endpoint returned a file body, `Absent` when the
endpoint returned 404. Pure data carrier so the per-verb classification
in `classify_verb_against_state` is exercisable from a fixture without
HTTP mocking. `pub` for the same cross-crate / inline-`cfg(test)` ban
reasons as [`VerbKind`](#verbkind).

## VerbFreshnessOutcome

The dispatch-time verb-freshness probe's outcome. `Probed(Vec<StaleVerb>)`
when the probe ran end-to-end (empty `Vec` = every verb fresh, non-empty
= reject); `Skipped(reason)` when the probe was bypassed because a
prerequisite was absent (no `GITEA_TOKEN`, no `forge.default_host`,
free-form `issue_body`) OR the forge probe surfaced a transport-class
error (5xx, network timeout, auth hiccup, TLS / JSON-parse failure).
The gate is fail-open across BOTH classes — neither a config gap nor a
transient forge outage must turn into a dispatch outage. See
`probe_result_to_outcome` for the `Result` → `Outcome` mapping and the
`#### VerbFreshness behavior` H4 for the operator-facing rationale.

#### VerbFreshness behavior

Verb-level freshness probe run at `captain dispatch` (issue #1256)
before the brief is submitted to `agentry:briefs`. The probe parses
brief `payload.issue_body` via `parse_verbs` (verb-line syntax
`CREATE | DELETE | REPLACE | UPDATE | MOVE  <crates?/path>[:<line>]
[<description>]`), fetches each verb's target file from
`target_repo@base_branch` via the same forge contents endpoint used
by `classify_ref`, and classifies via `classify_verb_against_state`.

A verb is **pre_applied** when the target-repo state already reflects
what the verb proposes:

- `CREATE <file>` → file exists at HEAD.
- `DELETE <file>` → file absent at HEAD.
- `UPDATE | REPLACE <file> <description>` → the symbol the verb
  *introduces* is found verbatim in the file at HEAD. The introduced
  symbol is the salient token (≥ 12 chars, alphanumeric / underscore /
  `::`) of the description's **first backtick code span**, or — when the
  description carries no code span — of the clause **before the first
  positional anchor marker** (`after`, `before`, `existing`, `following`,
  `near`, …). A positional anchor the verb merely names to locate the
  change (e.g. "add `X` after the existing `Y`") is NOT counted: `Y` is
  present at HEAD by definition, so counting it would falsely flag every
  insert-after-existing-anchor verb (#1427).
- `MOVE <src> <dst>` → src absent and dst present at HEAD.

When neither the first code span nor the introduced clause carries a
salient token ≥ 12 chars the UPDATE/REPLACE verb is NOT classified
pre-applied (the heuristic is conservative on false positives). The
anchor-exclusion likewise fails open: a description that states the
introduced symbol *after* a positional marker with no backtick span
(e.g. "before `X`, add new_symbol") yields an empty introduced clause
and is NOT flagged even if `new_symbol` is present — the probe prefers
a missed stale verb (caught by the coder's pre-commit self-review and
reviewer-claude) over blocking a fresh brief (#1427).

The dispatch CLI exits non-zero with a `stale_verbs` diagnostic listing
the pre-applied verbs whenever the probe finds ANY pre-applied verb.
Operator re-authors the brief with the stale verbs removed. The probe
runs only when the issue body contains at least one verb line (the
same predicate as `body_has_verb_syntax`); free-form prose bodies skip
the probe entirely (verbs absent ≠ stale).

A 404 for a `CREATE` verb means the file is absent (verb is fresh,
not pre_applied); a 404 for an `UPDATE`/`REPLACE`/`MOVE` verb means
the target file is absent (the verb is suspicious but NOT classified
pre-applied — the staleness gate is conservative on absence). A 404
for `DELETE` means the file is already gone (verb pre_applied). The
per-verb forge call returns `VerbFileState::Absent` on 404 — the 404
path is not an error.

**Transport-error fail-open.** Forge calls that fail with anything
other than 404 (5xx, network timeout, auth hiccup, TLS error, JSON
parse failure on a 2xx body) DO NOT block dispatch. The HTTP layer
surfaces the failure as `anyhow::Error`; the `probe_result_to_outcome`
helper maps any such `Err` into `VerbFreshnessOutcome::Skipped(reason)`
with a transport-error class label so the operator reading the
dispatch stderr sees the gate was fail-open rather than passing.
Rationale: the gate adds a check; a transient forge outage must not
turn into a captain-side dispatch outage. The fail-open scope is
intentionally wide — any error surfaced by the probe is treated as
"can't tell, proceed", never as "stale".

A `--allow-stale` flag for the rare "the diff will end up empty and
that's the intended outcome" case is deferred to a follow-up; v1 of
the gate is REJECT-only.
