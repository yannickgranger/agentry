# Pre-commit callers gate

The bounded context that owns the *coder's pre-commit orphan-API check*.
Distinct from `reviewer_fence` — that gate runs inside the reviewer
container *after* a commit lands; this one runs inside the coder
container *before* `git commit` and rejects the iteration if a newly
introduced `pub` item has zero in-repo callers and is not listed in the
documented-public-API allowlist.

The runtime helpers live in
`agentry_role_runtime::precommit_gate` and are wired into
`coder_claude_runner` between the optional `dead-pub-check` phase and
the `git commit` phase. The gate is opt-in via the `ra-query` binary's
presence: missing or failing `ra-query` degrades to "skipped" rather
than blocking, so a substrate hiccup does not strand the coder.
The gate's `ra-query callers` invocation is now routed through
`agentry_role_runtime::ra_query::RaQueryClient` (new spec:
`ra_query.md ## RaQueryClient`). No behavioral change to the gate policy.

## NewPubItem

One newly-introduced `pub` declaration discovered by parsing the unified
diff between `origin/<base>` and `HEAD`. Records the file path, the
new-file line number, the kind (`fn` / `struct` / `enum` / `trait` /
`type` / `const` / `static` / `mod` / `use`), the bare item name (the
identifier passed to `ra-query callers <name>`), and the workspace-stable
fully-qualified name (`<crate>::<bare_name>` for files under
`crates/<dir>/...`, or the bare name otherwise). The FQN is the key the
allowlist matches on, so it stays stable across `dead-pub-check`'s
position-form lookup and the human-edited TOML.

## PublicApiAllowlist

The list of fully-qualified names exempt from the gate's zero-caller
rule. Loaded from `docs/public_api_allowlist.toml` at gate-run time.
Entries are added when a pub item is documented external API or
cross-crate consumed in a way the in-repo caller-graph cannot see (e.g.
items consumed only by downstream binaries or tests outside the
workspace). An empty list rejects every new orphan pub.

## GateDecision

The outcome the gate produces — the runner pattern-matches on this to
decide whether to continue, skip, or emit `done failed` with cause
`pre_commit_callers_gate_failed`:

- `SkippedNoRaQuery` — the `ra-query` binary is absent on PATH; the gate
  is opt-in via its presence and degrades open.
- `SkippedResolverFailed(reason)` — a `ra-query callers` invocation
  failed mid-flight; degrade open rather than false-block.
- `Clean` — every new pub item has at least one caller OR is on the
  allowlist; commit phase proceeds.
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
  "workspace_root": "<absolute path, currently unused, reserved>"
}
```

`workspace_root` is accepted (and required to deserialise without error
when present) but the current implementation does not consume it —
`ra-query` is invoked from the caller's CWD. The field is reserved for
the post-G1 rename brief that will route the binary through
`agentry_role_runtime::precommit_gate`'s parser (which is workspace-
relative). Malformed stdin JSON is a hard failure: the binary writes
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

**Degrade-open on missing `ra-query`.** The very first call to
`ra-query callers` that returns `io::ErrorKind::NotFound` triggers the
`ra-query-unavailable` info line and an immediate clean exit. The gate
is opt-in via `ra-query`'s presence on PATH — substrate hiccups (binary
not yet installed in the container, PATH misconfigured) skip the gate
rather than block the commit. This mirrors the `SkippedNoRaQuery`
`GateDecision` produced by the runtime helpers in
`agentry_role_runtime::precommit_gate` for the library form of the
gate. *Other* `ra-query` errors (non-`NotFound` spawn failure,
non-success exit status, malformed JSON output) are absorbed at the
per-item level: the item is silently treated as "has callers" rather
than failing the run, so a single substrate hiccup mid-run never
false-blocks a commit. Only the up-front `NotFound` case is announced
as a degrade event in stdout.

**Parser invariant.** The binary delegates diff parsing to
`agentry_role_runtime::precommit_gate::parse_new_pub_items` (returning
`Vec<NewPubItem>`). The canonical concept owner is
`precommit_callers_gate.md ## NewPubItem`, owned by
`agentry_role_runtime::precommit_gate`; the prior
`validation.md ## AddedPubItem` H2 was removed conjointly with this
change (G1 drain). The IPC contract above is invariant under this
rename — only the internal parser call site moves.

#### Operational invariants

- INV-precommit_callers_gate-opt-in-via-ra-query-presence: **The gate is opt-in via the `ra-query` binary's presence.** Per H1: missing or failing `ra-query` degrades to 'skipped' rather than blocking. The gate's `ra-query callers` invocation is routed through `RaQueryClient` (see ra_query.md ## RaQueryClient) — the gate inherits the canonical degrade-open policy.
  [enforced-by: prose-only — gate construction checks RaQueryClient and short-circuits to GateDecision::Skipped when unavailable; behavioural coverage in precommit_gate integration tests with no ra-query; retire-when: never — opt-in via presence is doctrine to keep precommit-gate substrate-tolerant]

- INV-precommit_callers_gate-degrade-skipped-not-blocked: **A substrate hiccup MUST NOT strand the coder.** Per H1: failing `ra-query` produces `GateDecision::Skipped`, not `GateDecision::Block`. The orphan-pub check defaults to permissive when its evidence source is unavailable.
  [enforced-by: prose-only — match arm in gate decision logic at `crates/agentry-role-runtime/src/precommit_gate.rs`; behavioural coverage in precommit_gate ra-query-down integration tests; retire-when: never — degrade-skipped (not blocked) is doctrine]
