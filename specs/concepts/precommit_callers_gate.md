# Pre-commit callers gate

The bounded context that owns the *coder's pre-commit orphan-API check*.
Distinct from `reviewer_fence` — that gate runs inside the reviewer
container *after* a commit lands; this one runs inside the coder
container *before* `git commit` and rejects the iteration if a newly
introduced `pub` item has zero in-repo callers. There is no allowlist
escape hatch: wire the item into a call path or narrow it to `pub(crate)`.

The callers-gate helpers live in
`coder_precommit::precommit_gate` and are wired into
`coder_claude_runner` between the optional `dead-pub-check` phase and
the `git commit` phase. The gate is opt-in via its `ra-query` source being
reachable: an unreachable or failing source degrades to "skipped" rather
than blocking, so a substrate hiccup does not strand the coder.

**The coder's `ra-query` source is the sidecar, not a local binary.**
`spawner.md ## RaQuerySidecar` is authoritative that the toolchain-free coder
has no local `ra-query` (`RaQueryClient::is_available()` is always-false in the
coder — its *expected* state, not a hiccup), so routing the coder gate at a
local binary made it **permanently** degrade-open (the gap #2042 closes). When
a sidecar URL is supplied, the gate's `ra-query callers` query routes to the
coder's per-brief ra-query sidecar over MCP (`ra_query_callers`); the coder
runner threads the injected sidecar URL into the gate's IPC. Absent a sidecar
URL the query falls back to the local `coder_precommit::ra_query::RaQueryClient`
(`ra_query.md ## RaQueryClient`) — the path the *other* caller, the
`validators`-crate `DeadPubCheck` running in a toolchain-bearing container,
still uses. No behavioral change to the gate *policy* (orphan → block;
source-unavailable → skip); only the coder's source moves from local binary to
sidecar.

## NewPubItem

One newly-introduced `pub` declaration discovered by parsing the unified
diff between `origin/<base>` and `HEAD`. Records the file path, the
new-file line number, the kind (`fn` / `struct` / `enum` / `trait` /
`type` / `const` / `static` / `mod` / `use`), the bare item name (the
identifier passed to `ra-query callers <name>`), and the workspace-stable
fully-qualified name (`<crate>::<bare_name>` for files under
`crates/<dir>/...`, or the bare name otherwise). The FQN is the
workspace-stable identifier carried in the orphan finding, so it stays
stable across `dead-pub-check`'s position-form lookup.

## GateDecision

The outcome the gate produces — the runner pattern-matches on this to
decide whether to continue, skip, or emit `done failed` with cause
`pre_commit_callers_gate_failed`:

- `SkippedNoRaQuery` — the `ra-query` binary is absent on PATH; the gate
  is opt-in via its presence and degrades open.
- `SkippedResolverFailed(reason)` — a `ra-query callers` invocation
  failed mid-flight; degrade open rather than false-block.
- `Clean` — every new pub item has at least one caller; commit phase
  proceeds.
- `BlockersFired(findings)` — at least one orphan was found; the runner
  emits the findings and a terminal `done failed`.

#### Dead-pub-check binary IPC contract

`coder_precommit::bin::dead_pub_check` is the standalone executable form
of the gate — a thin binary that reads a unified diff on stdin, parses
it for newly-added `pub` items, queries `ra-query callers` for each, and
emits NDJSON findings on stdout. It is a behaviour-preserving port of
the bash gate removed in PR #133's follow-up; the binary shape gives
`file:line` accuracy from the diff hunk headers and structural immunity
to the empty-grep pipefail failure class that bit PRs #129/#130/#135.

**Distinct from `validation.md ## DeadPubCheck`.** That H2 owns the
validator-side concept — the Rust `Validator` impl inside the
`validators` crate that pipes diff JSON to the bind-mounted
`/usr/local/bin/dead-pub-check` binary and parses its NDJSON output back
into a `ValidatorReport`. This H4 owns the binary-side concept — the
IPC contract that binary exposes to whatever process is piping into it.
Two concepts in two bounded contexts (validation pipeline vs.
pre-commit callers gate); the validator is one caller of this binary,
the coder-runner's pre-commit phase is another.

The contract is fixed by the binary's CLI shape, not by a pub Rust
type: the binary's `Input` struct is private and the binary has no
library surface. The contract is documented here in prose because the
wire form is what consumers (validator, runner, future schedulers) bind
to.

**stdin.** A single JSON object on stdin, read to EOF before any
processing:

```json
{
  "diff": "<unified-diff text between origin/<base> and HEAD>",
  "workspace_root": "<absolute path, currently unused, reserved>",
  "sidecar_url": "<optional ra-query sidecar MCP base url>"
}
```

`workspace_root` is accepted (and required to deserialise without error
when present) but the current implementation does not consume it —
`ra-query` is invoked from the caller's CWD. The field is reserved for
the post-G1 rename brief that will route the binary through
`agentry_role_runtime::precommit_gate`'s parser (which is workspace-
relative). `sidecar_url` is **optional**: when present (the coder-runner
caller, which holds the injected per-brief sidecar URL), the callers query
routes to that ra-query sidecar over MCP (`ra_query_callers`) instead of the
local `ra-query` binary; when absent (the `validators`-crate caller in a
toolchain context) the local-binary path is used unchanged. Malformed stdin
JSON is a hard failure: the binary writes
`dead-pub-check: malformed stdin JSON: <serde error>` to stderr and
exits non-zero.

**stdout.** NDJSON, one JSON object per line, terminated by a single
summary line. Each finding object carries `severity`, `category`, and
category-specific fields:

- `{"severity":"warn","category":"dead-pub","file":<path>,"line":<u32>,"message":"newly-added pub <kind> '<name>' has zero callers in workspace"}`
  — emitted once per newly-added pub item that `ra-query callers`
  returned zero results for.
- `{"severity":"info","category":"ra-query-unavailable","message":"ra-query binary not on PATH; skipping dead-pub gate"}`
  — emitted *instead of* findings when `ra-query` is absent (see
  degrade-open below). When this line is emitted, processing halts
  immediately and no summary line follows.
- `{"severity":"info","category":"dead-pub-summary","message":"checked <total> newly-added pub items, <zero_callers> with zero callers"}`
  — emitted exactly once at the end of every normal run.

Consumers stream-parse stdout one line at a time and key off
`category` to dispatch. The summary's terminator semantics matter:
`dead-pub-summary` ends the stream on the happy path,
`ra-query-unavailable` ends the stream on the degrade-open path, and
their mutual exclusion lets a consumer detect "binary completed
cleanly" without a wrapping envelope.

**Exit codes.** The binary exits `0` on every path where stdout was
produced — including the zero-callers warn path and the
`ra-query-unavailable` degrade-open path. Findings are signalled in
stdout, not in the exit code. Non-zero exit (`1`) is reserved for IPC
malfunction: stdin read failure, malformed stdin JSON, or a stdout
write error. A consumer that sees exit `0` knows the binary's contract
was honoured even if findings indicate work to do; non-zero exit is the
"binary itself broke" signal.

**Degrade-open on an unreachable `ra-query` source.** The very first call to
`ra-query callers` that finds its source unreachable — the local binary
returning `io::ErrorKind::NotFound`, or (when a `sidecar_url` is supplied) the
sidecar MCP failing to connect or initialise — triggers the
`ra-query-unavailable` info line and an immediate clean exit. The gate
is opt-in via its source's reachability — substrate hiccups (binary not yet
installed, PATH misconfigured, or a sidecar still starting / crashed) skip the
gate rather than block the commit. This mirrors the `SkippedNoRaQuery`
`GateDecision` produced by the callers-gate helpers in
`coder_precommit::precommit_gate` for the library form of the
gate. *Other* `ra-query` errors (non-`NotFound` spawn failure,
non-success exit status, malformed JSON output) are absorbed at the
granularity of the invocation: every item the failed invocation was
resolving is silently treated as "has callers" rather than failing the
run, so a substrate hiccup mid-run never false-blocks a commit and
never produces a zero-callers finding. Under batched `callers`
invocations (`ra_query.md ## RaQuerySubcommand`) one invocation
resolves many items, so a failed batch absorbs to "has callers" for
**all** of its items — absorption granularity follows invocation
granularity; it is never finer. Only the up-front `NotFound` case is
announced as a degrade event in stdout.

**Parser invariant.** The binary delegates diff parsing to
`coder_precommit::precommit_gate::parse_new_pub_items` (returning
`Vec<NewPubItem>`). The canonical concept owner is
`precommit_callers_gate.md ## NewPubItem`, owned by
`coder_precommit::precommit_gate`; the prior
`validation.md ## AddedPubItem` H2 was removed conjointly with this
change (G1 drain). The IPC contract above is invariant under this
rename — only the internal parser call site moves.

#### Operational invariants

- INV-precommit_callers_gate-opt-in-via-ra-query-presence: **The gate is opt-in via its `ra-query` source being reachable.** Per H1: an unreachable or failing source degrades to 'skipped' rather than blocking. The source is the per-brief ra-query sidecar (MCP, `spawner.md ## RaQuerySidecar`) when a `sidecar_url` is supplied — the coder path — and the local `RaQueryClient` (ra_query.md ## RaQueryClient) otherwise — the toolchain-bearing `validators` path; the gate inherits the canonical degrade-open policy from whichever source applies.
  [enforced-by: prose-only — gate construction checks its ra-query source (sidecar MCP or local RaQueryClient) and short-circuits to GateDecision::Skipped when unreachable; behavioural coverage in precommit_gate integration tests with no source; retire-when: never — opt-in via source reachability is doctrine to keep precommit-gate substrate-tolerant]

- INV-precommit_callers_gate-degrade-skipped-not-blocked: **A substrate hiccup MUST NOT strand the coder.** Per H1: failing `ra-query` produces `GateDecision::Skipped`, not `GateDecision::Block`. The orphan-pub check defaults to permissive when its evidence source is unavailable.
  [enforced-by: prose-only — match arm in gate decision logic at `crates/coder-precommit/src/precommit_gate.rs`; behavioural coverage in precommit_gate ra-query-down integration tests; retire-when: never — degrade-skipped (not blocked) is doctrine]
