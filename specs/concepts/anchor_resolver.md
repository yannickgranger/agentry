# Anchor resolver

The anchor resolver resolves `orchestrator_types::contract::AssertionAnchor`
values against the local agentry workspace's cfdb keyspace and
`specs/concepts/` directory. It is a pure helper module: B6a lands the
resolver and its tests in isolation; B6b wires it into daemon intake so
the council's "every brief carries verifiable anchors" intent becomes a
runtime check, not just a documentation expectation.

The dispatch in `resolve_assertion` matches `AssertionAnchor` exhaustively
without a wildcard arm. Adding a new `AssertionAnchor` variant therefore
forces a deliberate resolver decision at the type-system level, not a
silent fall-through.

The cfdb path categorizes the outcome of `cfdb query` into three explicit
cases so a reviewer can tell spawn-failure apart from benign empty
results: spawn failed; process exited and stdout was empty (likely a
spawn or db-config error masquerading as success); process exited and
stdout was non-empty (parse the JSON regardless of exit status, because
cfdb is known to exit non-zero with `EmptyResult` warnings on
well-formed empty queries — `scripts/arch-check.sh` documents the same
behavior). The qname-injection guard rejects any qname containing a
double-quote character before constructing the Cypher string.

The spec-concept path is contractual, not fuzzy: it requires exact
case-insensitive ASCII equality between the requested section and an
ATX-style heading in the file. Path inputs are guarded against absolute
paths and parent-directory traversal before any filesystem read.

## ResolverContext

The lookup environment for the resolver. Carries the cfdb database path
and keyspace name used when shelling out to `cfdb query`, plus the
workspace-relative `specs/concepts/` directory used as the root for
spec-concept anchor lookups. Public so callers (B6b daemon intake, and
tests) can construct fixture contexts without daemon wiring.

The `SpecConcept.path` field is **relative to `specs/concepts/`, not the
repo root**. The resolver joins `ctx.specs_dir` (= `<workspace>/specs/concepts`)
with the path before reading; an anchor with `path = "agent_contract.md"`
resolves to `<workspace>/specs/concepts/agent_contract.md`. An anchor with
`path = "specs/dialect.md"` resolves to the malformed
`<workspace>/specs/concepts/specs/dialect.md` and the resolver returns
`NotFound`. Files outside `specs/concepts/` (such as `specs/dialect.md`)
are not anchorable as `SpecConcept` at all per `specs/dialect.md ##
Registry boundary` — use a `Behavior` anchor for briefs whose verifiable
surface lies outside the gated dir.

## AnchorResolution

The outcome of resolving a single anchor. `Resolved` means the anchor
was located in the source of truth (cfdb keyspace or spec file). 
`NotFound` carries a human-readable `reason` string explaining why
resolution failed; the cfdb path produces distinct reasons for spawn
failure, empty stdout, JSON parse failure, missing rows array, and an
empty rows array, so a reviewer reading a verdict can tell the failure
modes apart.

#### Grounded-fact re-execution (the accountability outcome split)

The resolver is the single re-execution engine for the accountability spine
(`brief_contract.md ## Assertion`, `#### Grounded-fact accountability`): it
replays *post-condition* assertions at gate-6 against the coder's head-SHA, and
*premise* assertions at intake against the brief's base-SHA — same anchor union,
same resolver, the scope only chooses which materialized snapshot
(`intake_validation.md`) the lookup runs against. Re-execution is **structural —
"the claim still holds against the SHA-pinned snapshot"** (qname exists,
qname→file, heading exists, cfdb-row membership), compared against the
assertion's captured result; it is **never an exact-match of stdout and never
run against live HEAD** (a true fact whose line moved would false-reject).

The accountability outcome the daemon acts on must distinguish two failure
modes the present `reason` string already categorizes but collapses into one
`NotFound`:

- **`FactAbsent`** — the tool ran cleanly over a valid snapshot and the fact is
  absent (non-empty-process exit, well-formed empty rows / no matching heading).
  This is a true negative → the daemon **rejects** the brief
  (`rework_needed: stale-or-fabricated-fact`). This is the only outcome that
  means the fact is false.
- **`ToolUnavailable`** — the tool could not run a clean check (spawn failure,
  empty stdout masquerading as success, snapshot un-materialized, base-SHA
  unresolvable, JSON parse failure). This is "can't tell" → **bounded retry,
  then fail-open** (a transient infra flake must never become a dispatch
  outage — the established `VerbFreshnessOutcome::Skipped` discipline). It is
  NOT a rejection.

Collapsing the two is the soundness gap that makes a bare "reject on
non-reproduction" rule unbuildable: a down cfdb and a fabricated fact would be
indistinguishable. The categorization the cfdb path already performs (spawn vs
empty-stdout vs non-empty) is exactly this split surfaced as the typed
accountability outcome.

The two position-free anchor variants — `Rg` and `RaQuery`
(`brief_contract.md ## AssertionAnchor`) — extend the exhaustive,
wildcard-free `resolve_assertion` match: each forces a deliberate resolver arm.
`Rg` resolves a deterministic pattern+glob to its match-set over the pinned
snapshot; `RaQuery` resolves a uniquely-named pub symbol's existence/shape and
returns `ToolUnavailable`-class tension (never a silent first match) when the
name is non-unique or non-pub — that class routes to the verifier tier, never
to a guess (the carve-out in `brief_contract.md ## Assertion`).
