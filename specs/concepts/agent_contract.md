# Agent contract

The bounded context that owns *what appears on the agent's NDJSON wire*.
Every line on the agent's NDJSON wire is parsed as one `Event` — either
emitted by the agent itself or XADDed onto the agent's brief trace stream
by an external producer (watchdog Status, operator RetryRequested); every
event surfaces on the brief's trace stream; the terminal event is the one
that carries an `EventVerdict`. This is Published Language between
`execution` and every containerised agent, regardless of substrate or
language.

## EventVerdict

Terminal outcome an agent declares in its own stdout: shipped, failed, or
escalated. Distinct from the team-level `outcome::Verdict` — this one
travels on the NDJSON wire; the team-level one is persisted as the brief's
verdict. Kept separate so the agent's self-report cannot silently overwrite
the daemon's reasoned conclusion.

## ToolCall

A tool-invocation attempt emitted by the agent: the tool name and a JSON
args payload. The permit broker checks each one against the permit's
`ToolAllowlist` and, for filesystem writes, against the permit's
`PermitScope`.

## EventKind

The sum type over all event shapes on the agent's NDJSON wire: freeform
event, tool call attempt, tool-refused refusal, inter-role message, log
line, finding, status, retry-requested, infra-blocker, done/terminal.
Serialised with a `type` discriminator tag so each NDJSON line is
self-describing.

A `tool_refused` variant carries a tool-invocation refusal — either by
`claude --allowedTools` pre-spawn fencing or by the daemon's permit broker
post-hoc audit. Carries `tool` and an optional `command` (the concrete
invocation string when available, `None` when the refusal was on the tool
name alone).

A `finding` variant carries one review finding; the spawner accumulates
findings and attaches them to the team-level Verdict when the `Done` event's
verdict is `ReworkNeeded`.

A `retry_requested` variant carries an operator-initiated retry signal:
`actor` and `reason`. Surfaces on the brief's trace stream and is decoded
by the lifecycle EventSource into `BriefEvent::RetryRequested`. XADDed
onto the agent's trace stream by an external producer (operator CLI,
dashboard button, external script), not emitted by the agent itself.

A `status` variant carries a watchdog-emitted diagnosis: the agent id,
the selector that matched it, an `ok`/`stuck` boolean pair, the
diagnostician's natural-language reason, and the trace event ids that
backed the judgment. Watchdog ticks XADD Status events to the agent's
brief trace stream so projector watermarks advance consistently and
downstream consumers (dashboards, captain stdin-daemon, future
commandant officer council) read them on the same wire as every other
agent event.

An `infra_blocker` variant carries an agent's structured notice that it hit a **real** infrastructure blocker — a required tool, service, or credential genuinely unavailable that it cannot work around. Carries `detail` (a one-line description). **Non-terminal**: unlike `done`, the agent may continue or fail afterwards; the signal is advisory, surfaced to the operator/dashboard on the same trace wire as every other event. **Agent-emitted** (distinct from `retry_requested`, which is external→agent): the agent emits a line-anchored `<<AGENTRY_INFRA_BLOCKER>>` sentinel that `claude::stream_claude_via_stdin` detects and re-emits as this typed event (Slice B). Distinct from `tool_refused` (a specific tool-call denial by the allowlist/permit broker) — `infra_blocker` is the agent's own judgment that the environment lacks something load-bearing.

The same signal also has an **observer source**: a watcher role may emit `infra_blocker` about *third-party* infrastructure it monitors, not only its own environment. The canonical case is the ci-watcher classifying a CI failure — when the failing job is an *infrastructure* failure (the runner ran out of disk, went offline, or was cancelled by the system) rather than a *code* failure (test / clippy / build) — and surfacing it as `infra_blocker` instead of routing the brief back to the coder. The source differs (the agent's own environment vs an observed external system); the signal is identical — advisory, non-terminal, on the trace wire. Because an infra-classified failure is not a code defect the coder can act on, it does **not** consume the brief's rework budget (see `brief_retry_budget.md` `INV-InfraBlockerNoBump`) and escalates per `must_decide_human.md` rather than looping back. (The producer type + agent source landed in #1601; the observer/ci-watcher source is realized by #1656.)

#### Refusal observation (`tool_refused`)

The `tool_refused` variant is the wire form of the **refusal observation**
concept (folded here from the former standalone `refusal.md`, #247: its only
owned type is this `EventKind` variant). When Claude's `--allowedTools` fence
rejects a tool call, or the daemon's permit broker post-hoc audit kills a
`tool_call` event outside the role's `ToolAllowlist`, the substrate emits
`tool_refused`. Refusal events let the dashboard, captain, and future
officer-council roles distinguish *the agent tried and was stopped* from
*the agent chose not to act*.

Refusal is **not** a verdict. A refused tool is a single event mid-run; the
role keeps running unless it chooses to escalate. The daemon does not promote
a `tool_refused` to a terminal `done failed` automatically — that policy
belongs to the role's prompt and the permit broker's kill threshold, not to
the wire format.

- INV-refusal-typed-parse-only: **Refusal events are emitted ONLY via the JSON-strict `parse_tool_refusal` helper + `emit_tool_refused`; no free-form refusal text reaches the trace stream.** `stream_claude` parses each transcript line via `parse_tool_refusal` and only emits `tool_refused` when the JSON-strict shape matches `"type":"tool_use_denied"` or `"permission_denied":true`.
  [enforced-by: prose-only — single parse-and-emit site in `crates/agentry-role-runtime/src/claude.rs` (stream_claude consumer); behavioural coverage in refusal parse tests; retire-when: arch-ban-tool-refused-emit-outside-stream-claude — when a cypher rule can detect a `tool_refused` event emission outside the canonical helper, promote]

- INV-refusal-emit-on-claude-or-permit-broker: **`tool_refused` events have exactly two producers: Claude's `--allowedTools` fence (refusal at the model-process boundary) and the daemon's permit broker (post-hoc kill of a `tool_call` event outside the role's `ToolAllowlist`).** The daemon-side permit-broker producer is future work; the Claude side is canonical today.
  [enforced-by: prose-only — `stream_claude` parses Claude refusal output; daemon permit-broker future-work tracking; retire-when: never — the two-producer boundary is doctrine]

## DoneReason

Optional structured cause attached to a terminal `Done` event when the
verdict was forced by an unexpected exit, a timeout, or an external signal,
rather than by the role's happy path. Carries a short symbolic `cause`
("unexpected_exit", future: "timeout", "signal") and an optional
`exit_code` if known at the emit site. Also carries `disagreements:
Vec<DisagreementSummary>` (default empty): populated by the coder runner
when self-review found unapplied verbs but every miss carries
`applied_form` + `rationale` (deliberate disagreement, not failure);
carried via the `Done` event so the daemon's translator can emit
`BriefEvent::CoderDisagreed` without reading a separate redis key; empty
when `cause != "self_review_disagreed"`. Absent on roles that called
`emit_done` explicitly with a normal verdict.

## DoneGuard

Drop guard owned by every Rust role binary. Constructed at the top of
`main`. On normal exit the role calls `emit_done(verdict, ...)`, the guard
sees a flag and no-ops on drop. On panic / `?`-bubbled error / abrupt
return, the flag is unset and `Drop` synthesises `done failed` with
`reason: { cause: "unexpected_exit", exit_code: None }`. Closes the
silent-exit failure class structurally — the substrate always sees a
terminal `Done` event for every spawned role, and the daemon never has to
synthesise generic "agent exited without done event" verdicts.

The `BASH_PRELUDE` `EXIT` trap (legacy bash heredoc roles) does the same
job for roles that haven't migrated yet; both patterns coexist until EPIC
\#161 ports every role to Rust.

## StreamErr

Failure type returned by the `stream_claude` lib helper that Rust role
binaries use to invoke `claude -p --output-format stream-json --verbose`.
Distinguishes the two failure modes the daemon's projector parses
differently:

- `ClaudeFailed { exit_code, detail }` — `timeout(1) claude -p ...`
  exited non-zero (or the spawn itself failed). `exit_code` is `124` for
  wall-clock timeouts, `127` for command-not-found, the child's actual
  code otherwise; `-1` reserved for spawn / wait failures. `detail`
  carries the tail of stderr (≤4 KiB).
- `TranscriptEmpty { path }` — the child reported success, but the
  transcript bind-mount could not be written (rootless podman subuid
  mismatch on `/transcripts` is the dominant cause). Surfaced explicitly
  so the operator sees the real failure mode rather than a downstream
  parse error.
- `ScopeKilled { tool, path }` — the in-stream permit fence killed the
  session: a write-tool line (including one emitted by a spawned
  subagent) targeted a path outside the signed `fs:write` scope. `tool`
  is the offending tool, `path` the out-of-scope target. Distinct from
  `ClaudeFailed` so the verdict carries the real cause
  (`scope_violation_kill`) instead of a cause-less `claude_failed` —
  the unfaithful shape that let three rounds of one brief die invisibly
  on the same `/tmp` scratch write (#1777,
  `docs/rca/brf_work_1762_converging_no_bump.md`).

Both variants are wire-compatible with the bash `stream_claude` helper's
emit shape. Roles that catch a `StreamErr` emit a degradation event and
either `done failed` (hard error) or — for soft-fail call sites like the
coder exitpoint's self-review — degrade to a permissive default and
proceed.

## Event

A timestamped event: `Ts` + `EventKind`. The unit that the spawner reads
off stdout, writes to the trace stream, and (for `ToolCall`) audits.

## Provider

Which AC verifier provider an `ac-verifier-runner` invocation runs:
`Claude`, `Gemini`, `Grok`, or `Mistral`. Each variant maps 1:1 to a
bind-mounted host binary on `PATH` inside the container (`ac-verifier`,
`ac-verifier-gemini`, `ac-verifier-grok`, `ac-verifier-mistral`) — the
strings the bash port's `command -v` pre-flight checks looked for, kept
wire-compatible by `binary_name`. `parse(&str)` accepts the lowercase
`--provider` flag value and returns `None` for anything outside the closed
set, surfaced by the binary as a "bad --provider flag" degradation event.

## SelfReviewResult

Parsed shape of the coder's optional self-review claude reply
(`{all_applied, unapplied}`). `parse_self_review_object` strips fences,
slices between the first `{` and last `}`, and decodes the object —
returning `None` when the reply is not a parseable JSON object so the
caller can apply the soft-fail tolerance (degrade to `all_applied: true`
and proceed). When `all_applied: false`, the runner emits one
`completeness` blocker per `UnappliedVerb` in `unapplied` (carrying the
verb description, the applied form, and the rationale) and, after
exhausting the bounded retry loop at `## CoderSelfRetry`, `done failed`
with cause `self_review_unapplied_after_retries` (the legacy cause string
`self_review_unapplied` remains a daemon-side alias for one release cycle).

## UnappliedVerb

One entry in a `SelfReviewResult.unapplied` list. Carries the original
brief verb (`verb`), the form actually committed (`applied_form`, may be
empty when the verb was simply not done), and the coder's natural-language
`rationale` for any deliberate deviation. The structured shape lets the
captain see *why* the diff diverges from the literal brief without
digging redis traces — the rationale is composed into the
`completeness` blocker message and surfaces in the `agentry:verdicts`
stream and the dashboard. `parse_self_review_object` accepts both the
new object form `{verb, applied_form, rationale[, spec_ref]}` and the
legacy plain string form (back-compat with already-deployed coders),
promoting the string into an `UnappliedVerb` with empty `applied_form`,
`rationale`, and `spec_ref: None`. Empty `rationale` signals an honest
miss; non-empty rationale signals a deliberate convention-driven deviation
that the captain may later choose to accept.

The optional `spec_ref` field is the lane-1 citation: when the coder
resolved toward an enforced authority rather than parking, it provides the
`SpecSliceRef` that mandated the approach. Presence/absence of `spec_ref`
determines the `DisagreementLane` for the corresponding
`DisagreementSummary` — see `## DisagreementLane`. Emission-side
validation is presence/shape only (non-null, `concept_doc` and `heading`
both non-empty); whether the citation actually adjudicates the tension is
verified by the reviewer tier (#1741b).

#### Two-lane disagreement resolution

When the coder's self-review finds the diff diverging from the literal
brief text, the divergence resolves through one of TWO lanes — the same
factual/semantic split the recon reconciliation table already ratifies
(`recon_gate.md #### Re-run-and-compare`: "the factual rows
self-adjudicate with no human in the loop") and that FRAME-REVIEW applies
captain-side (decide facts / surface tensions):

1. **Grounded self-adjudication (non-pausing).** When an enforced
   authority decides the tension — a `specs/concepts/` heading, a fence,
   an acceptance criterion, or the brief's own coherent majority against
   one stale clause — the coder resolves toward that authority, ships, and
   emits the resolution record (the same `verb` + `applied_form` +
   `rationale` triple) **with `spec_ref` MANDATORY and non-null**: the
   citation of the deciding authority. An ungrounded resolution (no
   citable authority) is invalid in this lane by construction. The record
   rides the existing `Done` wire and the reviewer verifies post-hoc that
   the cited authority actually decides the tension — a resolution whose
   `spec_ref` does not adjudicate it is a Blocker.
2. **Park (pausing — the existing `CoderDisagreed → operator_decision`
   path).** Reserved for tensions NO enforced authority resolves —
   genuine intent ambiguity, where only the captain knows which reading
   is meant. Unchanged semantics.

**The discriminator is the citation, not the coder's judgment**: the
coder never decides from taste — no citable enforced authority means no
lane-1 resolution, park. WHY: lane 1 keeps machine-decidable tensions out
of the decision queue (a stale parenthetical contradicted by a verb, an
AC, and a fence cost two human-grade park cycles —
`brf_work_1728_mission_gatherer_v2`/`v3`, 2026-06-09, whose park records
carried `spec_ref: null`: the review never consulted the spec layer);
lane 2 keeps the captain's queue pure judgment, which is load-bearing for
the in-agentry Captain (`mission.md ## The loop`) — a tier-2 queue that is
90% fence-resolved noise trains the captain role toward rubber-stamping,
and a rubber-stamping adjudicator launders tensions instead of deciding
them.

[enforced-by: `DisagreementLane` field on `DisagreementSummary` —
`classify_self_review_unapplied` derives the lane from `UnappliedVerb.spec_ref`
presence (non-null → `GroundedSelfAdjudication`; null → `Park`); enforcement is
structural (lane IS the citation's presence, no coder taste involved); reviewer-side
spec_ref-adjudication check that the citation actually adjudicates lands with
#1741b]

## DisagreementLane

The lane a coder disagreement resolved through — the wire-level
discriminator on `DisagreementSummary` realizing the two-lane contract
(`agent_contract.md #### Two-lane disagreement resolution`):

- **`GroundedSelfAdjudication`** — an enforced authority (a
  `specs/concepts/` heading, a fence, an acceptance criterion, or the
  brief's own coherent majority against one stale clause) decided the
  tension; the coder resolved toward it and shipped. In this lane
  `spec_ref` is **MANDATORY and non-null** — the citation of the deciding
  authority. An ungrounded record (no citable authority) is invalid in
  this lane by construction; the reviewer verifies post-hoc that the
  cited authority actually adjudicates the tension, and a non-adjudicating
  citation is a Blocker.
- **`Park`** — no enforced authority resolves the tension (genuine intent
  ambiguity); the record rides the existing
  `CoderDisagreed → operator_decision` park unchanged.

The discriminator is the citation, not the coder's judgment: no citable
enforced authority means no lane-1 resolution — park.

Maps to `pub enum DisagreementLane`. Defaults to `Park` on deserialization
so every already-persisted `DisagreementSummary` record without the field
parses with existing park semantics intact.

## CoderSelfRetry

Bounded in-runner self-retry loop owned by the coder exitpoint phase.
Entirely intra-role — lives inside one coder container's lifetime, never
crosses the wire to the daemon — and independent of the cross-role retry
budget at `brief_retry_budget.md ## RetryBudget`.

Trigger conditions: (a) the acceptance command exits non-zero during the
exitpoint phase; (b) the self-review claude reply parses as a
`SelfReviewResult { all_applied: false, .. }` with no captured
rationale-disagreement (the disagreement path —
`SelfReviewClassification::Disagreement` — stays unchanged and is NOT
subject to this retry).

Mechanism: the coder runner constructs a retry prompt carrying the failure
detail (acceptance stdout+stderr tail, or the self-review unapplied verb
list) plus the current diff and an instruction to fix, calls `stream_claude`
again on a retry-tagged stream (`.coder-retry-ac-<N>` for acceptance,
`.coder-retry-sr-<N>` for self-review), then re-runs the failing gate.

Bound: `CoderSelfRetry::DEFAULT_MAX_ATTEMPTS = 2`. Per-gate counter;
acceptance and self-review do not share the budget. Exhausting one gate's
counter does not consume the other gate's budget.

Cosmetic-lint bonus (acceptance gate only): when an acceptance failure's
captured output is dominated by polish-only clippy lints (pedantic,
nursery, doc-markdown, lifetime elision, redundant-closure,
single-match-else, must-use-candidate, missing-errors-doc, and similar —
the full classifier is `is_cosmetic_lint_dominated` over
`COSMETIC_LINT_NAMES` in code), the runner grants `+COSMETIC_LINT_BONUS`
extra attempts on top of `DEFAULT_MAX_ATTEMPTS` for that acceptance loop.
A failure carrying any `error[E####]` compile diagnostic is never
cosmetic-dominated — the rule is for warn-grade churn, not type errors.
The bonus is sticky once granted (the upgraded budget stays in effect
for the remaining acceptance retries in that loop) and capped — the
constant `COSMETIC_LINT_BONUS` MUST stay in `1..=8` to bound wall-clock
runtime, enforced by compile-time `const _: () = assert!` guards
adjacent to the constant declaration so the bound holds on every
build, not only when tests compile. A caller that constructs
`CoderSelfRetry { max_attempts: 0 }` has explicitly opted out of all
retries; the cosmetic bonus does NOT silently re-enable retries in
that mode — zero means zero. The bonus does NOT apply to the
self-review gate. Precedent: the graph-specs-rust
`brf_work_gsr_102_verb_anchoring_v{1,2,3}` family exhausted the
2-attempt default while spinning on pedantic+nursery storms; the
agentry-side bonus is the defense (issue #1255).

Terminal causes after budget exhausted: `acceptance_failed_after_retries`
(replaces `acceptance_failed`) and `self_review_unapplied_after_retries`
(replaces `self_review_unapplied`). The legacy cause strings remain as
accepted aliases for one release cycle for daemon-side compatibility —
the runner emits the new strings.

Independence: this loop does NOT consume the cross-role retry budget at
`brief_retry_budget.md ## RetryBudget`. The two budgets are orthogonal —
exhausting the intra-role loop emits `done failed` which then feeds the
cross-role rework loop the same way as today's first-attempt failure.

Graph-specs anchor: H2 anchors to `pub struct CoderSelfRetry` in code.

## CoderIo

IO adapter trait injected into `CoderSelfRetry::run_acceptance` and
`CoderSelfRetry::run_self_review`. Abstracts the concrete side-effects
(running acceptance, staging files, diffing, streaming claude, formatting)
so that the retry logic can be unit-tested with a stub and the production
adapter (`IoImpl` in `coder_claude_runner`) stays in the binary layer.

Methods: `run_acceptance(cmd) -> Result<(), Vec<u8>>` (non-zero exit =
`Err(stderr)`), `stage_all() -> io::Result<()>`, `diff_staged_against_base`,
`stream_claude(brief_id, tag, prompt) -> Option<String>` (soft-fail =
`None`), `diff_working_tree_head -> String`, `fmt_all`.

Distinct from `CoderSelfRetry`: `CoderSelfRetry` owns the retry *policy*
(count, cause strings, done-event emission); `CoderIo` owns the *effects*.
Separating them keeps the policy testable without spawning real processes.

Graph-specs anchor: H2 anchors to `pub trait CoderIo` in code.

## PlannerPayload

The parsed, role-local view of a meta-brief startup bundle as the planner
runner consumes it: `brief_id`, `intent`, `success_criteria`,
`child_topology` (default `agentry-self-host-v0`), `max_children` (default
10), `base_branch` (default `develop`), `target_repo` (default
`yg/agentry`). Built by `parse_planner_payload` once at the top of the
runner's `main` so subsequent prompt assembly, response capping, and
child-brief construction share the same materialised context rather than
re-walking JSON pointers per call site. Defaults mirror the bash
`jq -r '... // "..."'` fall-throughs of the legacy
`PLANNER_CLAUDE_AGENTRY_SCRIPT` bash heredoc.

## RebaserPayload

The parsed, role-local view of a chained rebaser brief as the
pr-rebaser-runner consumes it: `target_repo` (default `yg/agentry`),
`pr_number`, `branch` (required), `base_branch` (default `develop`),
`forge_host` (required — no fallback; the daemon's spawner cascade
guarantees this field is populated, per substrate gap #588). Built by
`parse_rebaser_payload` once at the top of the runner's `main` so
subsequent fetch / checkout / rebase / push commands share the same
materialised context. Defaults for the optional fields mirror the bash
`jq -r '... // "..."'` fall-throughs of the legacy
`PR_REBASER_AGENTRY_SCRIPT` bash heredoc; the historical inline
placeholder fallback for `forge_host` was removed by the substrate
gap #588 fence so a daemon misconfiguration surfaces immediately at
runner startup rather than as a misleading DNS failure later.

## PayloadError

Reason a `parse_rebaser_payload` call rejected a startup bundle. Two
variants: `MissingBranch` (an absent or empty `brief.payload.branch`
cannot be rebased) and `MissingForgeHost` (an absent or empty
`brief.payload.forge_host` — the substrate gap #588 fence, since the
daemon's spawner cascade guarantees this field is populated and a
missing value means the daemon failed to inject it, not that the runner
should fall back). The runner maps each variant to an error event and
`done failed` so misrouted briefs surface a diagnostic instead of
silently no-op'ing. Sibling type to `SelfReviewResult` and
`BriefContext` — a structured, exhaustive error domain rather than
`String`.

## RebaseOutcome

Tri-state classification of a `git rebase origin/<base>` invocation:
`Success` when the rebase exit code is 0; `Conflict` when the exit is
non-zero AND `git status --porcelain=v2 -uno` reports unmerged paths
(human-resolvable merge conflicts surfaced as findings); `Fatal` when
the exit is non-zero with no unmerged paths (substrate failure such as
a missing ref or detached worktree). The pr-rebaser-runner's
`classify_rebase` returns this so the success / push and conflict /
abort branches stay separately testable from the I/O around them.

**Successful-rebase handoff (#1799).** A successful rebase + push is
not the end of the chain — the force-pushed head has no
`brief-fsm-shipped` context (a commit status is per-SHA), so without a
downstream watch leg the PR is mechanically unmergeable and no
surviving actor can re-open the rail (the #1799 wedge: the parent
watcher verdicts at chain-trigger time and the single-node rebaser
topology has no watch node). After a successful push the
pr-rebaser-runner therefore emits the SAME handoff message the shipper
emits (`pr_number`, `pr_url`, the new `head_sha` — the
[`PrCreateResponse`](#prcreateresponse) handoff contract), addressed
downstream, so a CI-watch node in the rebaser topology consumes the
existing contract unmodified: it polls the new head, the rail publishes
`success` when the FSM walks into the watch node (the re-earn path,
`specs/drafts/fsm_merge_rail.md`), and the watcher's merge loop lands
the PR. **Single-shot bound:** the rebaser-topology watch leg MUST NOT
chain-trigger a second rebaser — a rebase chain is one link long; a
head that is STILL unmergeable after a successful rebase terminal-fails
the child (publishing nothing, per the chained-child failure guard) and
leaves the decision with the operator. Unbounded rebase-of-rebase
recursion is the alternative, and it converts a develop-moves-fast
afternoon into an infinite chain of children.

## FailureCause

Closed enumeration of the diagnostic cause slugs the pr-rebaser-runner
emits on `done failed` (issues #1176, #1189). Each variant maps to a
single failure site in `pr_rebaser_runner.rs::main`; the slug returned
by `FailureCause::slug()` becomes `DoneReason.cause`, which the spawner
propagates onto `Verdict.reason` as `cause:<slug>`. Closes the silent
`pr-rebaser-agentry verdict=Failed` surface — without a cause slug,
operators staring at the terminal verdict had no machine-readable
handle for triage and no way to distinguish `git_fetch_branch_failed`
from `git_push_failed` without grepping the trace stream.

Variants and their failure sites:

- `WorkspaceMissing` — `/workspace` has no `.git` directory
  (daemon-side workspace materialization didn't produce a checkout).
- `CdWorkspaceFailed` — `std::env::set_current_dir(/workspace)`
  returned `Err`.
- `GitFetchBaseFailed` — `git fetch origin <base_branch>` non-zero exit.
- `GitFetchBranchFailed` — `git fetch origin <branch>` non-zero exit.
- `GitCheckoutFailed` — `git checkout <branch>` non-zero exit.
- `GitRebaseSpawnFailed` — `Command::output` returned `Err` for `git
  rebase`.
- `GitRebaseFatal` — `git rebase` non-zero exit with no unmerged files
  (sibling to `RebaseOutcome::Fatal`).
- `GiteaTokenMissing` — `GITEA_TOKEN` env absent or empty.
- `GitPushFailed` — `git push --force-with-lease` non-zero exit
  (typical: stale lease or permission denied).
- `GitPushSpawnFailed` — `Command::output` returned `Err` for `git
  push`.

Slug stability is enforced by `failure_cause_slugs_are_stable` and
`failure_cause_slugs_are_unique` in
`tests/groups/runners/pr_rebaser_runner.rs` — the slug strings are the wire form
on the operator-visible `Verdict.reason` field and any rename silently
breaks downstream classifiers, dashboards, and log-grep. Sibling type
to `## PayloadError` (bundle-parse domain) — the two together cover
every failure path in the runner's main.

## PrePushRebaseDecision

Tri-state classification of the shipper-runner's pre-push `git rebase
FETCH_HEAD` invocation: `Proceed` when the rebase exit code is 0 (push
step is reached); `AbortConflict` when the exit is non-zero AND
`git status --porcelain` reports unmerged paths (the coder branch has
diverged from the freshly-fetched base unresolvably); `AbortFatal` when
the exit is non-zero with no unmerged paths (substrate failure such as a
missing FETCH_HEAD or git spawn error). `classify_pre_push_rebase`
returns this so the proceed / abort branches stay separately testable
from the I/O around them. Pre-push fetch + rebase closes the
develop-advances-during-coder-run race window that would otherwise
produce a stale-base PR with `mergeable=false` once the forge recomputes
mergeability against the current develop tip; sibling fix to
ci-watcher's chained pr-rebaser fallback for the
develop-advances-during-CI-poll case.

## ShipperPayload

The parsed, role-local view of a brief startup bundle as the shipper
runner consumes it: `brief_id`, `target_repo` (default `yg/agentry`),
`base_branch` (default `develop`), `pr_title` (default `auto(<brief_id>)`),
`pr_body` (default `Agentry-produced PR. See brief trace stream.`), and
`forge_host` (required — no fallback; the daemon's spawner cascade
guarantees this field is populated, per substrate gap #588). Built by
`parse_shipper_payload` once at the top of the runner's `main` so the
subsequent push, PR-create, and ci-watcher hand-off share one
materialised context rather than re-walking JSON pointers per call site.
Defaults for the optional fields mirror the bash `jq -r '... // "..."'`
fall-throughs of the legacy `SHIPPER_AGENTRY_SCRIPT` bash heredoc.

## ShipperPayloadError

Reason a `parse_shipper_payload` call rejected a startup bundle. Today
the only variant is `MissingForgeHost` — the substrate gap #588 fence:
the daemon's spawner cascade guarantees `brief.payload.forge_host` is
populated, so a missing value at the runner means the daemon failed to
inject it, not that the runner should fall back to a non-routable
placeholder. The runner maps the variant to a `done failed` with cause
`forge_host_missing_in_bundle`. Sibling type to `PayloadError` — a
structured, exhaustive error domain rather than `String`.

## PrCreateResponse

Parsed shape of the forge `POST /repos/.../pulls` response — the bits the
shipper hands off to `ci-watcher-agentry` via `emit_message`: `pr_number`
and `pr_url`. `parse_pr_response` returns `None` when `html_url` is
missing or empty (the bash `[ -z "$pr_url" ] || [ "$pr_url" = "null" ]`
failure check), which the runner treats as a fatal `done failed` so a
malformed forge response cannot ship a brief that has no PR to watch.

## PrCreateOutcome

The classified result of the shipper's ship-after-push PR step, replacing
the create-only success/failure binary. Ship-after-push is idempotent: the
branch push has already updated whatever PR exists for `(head, base)`, so
the PR step's job is to GUARANTEE an open-or-merged PR exists and hand its
identity to the ci-watcher — not to insist on having created it.

- `Created` — the forge accepted the create call; carries the new PR's number,
  URL, and head SHA (the `PrCreateResponse` fields).
- `AdoptedExisting` — an OPEN PR for the same `(head, base)` already exists
  (forge 409 on create, or found by a pre-create query). The push already
  updated its head; the shipper adopts it: re-emits the shipper-shaped handoff
  (pr_number, pr_url, post-push head SHA — the same message contract the
  `RebaseOutcome` rail re-emits) and the leg verdicts Shipped. At most the
  title/body are updated.
- `AlreadyMerged` — a MERGED PR for the same head exists; the work is on the
  base branch. Success: nothing to watch, the leg verdicts Shipped with the
  merged PR identity.
- `RejectedClosed` — a CLOSED-unmerged PR for the same head exists and the
  forge refuses a new one. A genuine failure carrying that motive — the only
  variant that routes to Failed.

A second traversal of the ship leg — rework re-ship after a CI-red round,
a re-walk, any future legitimate repeat — lands on `AdoptedExisting` instead
of dying on the forge's duplicate-PR 409. An existing open PR is the success
state of ship-after-push, never an error (#1899; the
brf_work_1863_frame_anchor_existence_v1 scar where a 409 verdicted a
converged, green, subsequently-merged brief `acceptance_failed`).

Distinct from `PrCreateResponse`, which is the parsed shape of one successful
forge create/lookup response (the pr_number + pr_url handoff payload);
`PrCreateOutcome` classifies WHICH ship-after-push situation produced that
identity (or the one failure that produces none). Distinct from
`RebaseOutcome`, which classifies the pr-rebaser's rebase attempt on an
already-adopted PR.

## AttemptResult

The outcome of one merge-POST attempt as the ci-watcher's retry loop
classifies it: `Ok(http_code, body)` when curl returned an HTTP code,
or `Err(detail)` when the curl invocation itself failed before any
code was received. Sibling input type to `MergeRetryOutcome` — the
caller-supplied `do_post` closure into `run_merge_retry_loop` returns
one per attempt, decoupling the loop's decision logic from the actual
HTTP transport so the test crate exercises the loop without a live
forge.

## MergeRetryOutcome

Terminal classification the ci-watcher's `run_merge_retry_loop` reaches
after exhausting attempts or hitting a definitive HTTP code. `Merged
{ attempt }` maps to `done shipped`. `NonTransientFail { code, detail,
attempt }` maps to `done failed` — these are real merge errors
(authorization, malformed body, server fault) that the rebaser cannot
fix. `ExhaustedTransient { code, detail }` is the dominant
concurrent-dispatch race: persistent 405/409 from the merge POST
because `develop` advanced between the GET-mergeability check and the
POST attempt. The runner routes that variant through the same
`chain_trigger_pr_rebaser` helper the GET-side `mergeable=false`
branch uses, eliminating the manual-rebase requirement for the
post-merge-POST race.

## PollExhaustOutcome

Terminal classification the ci-watcher reaches when its poll loop
exhausts the config-resolved `max_polls()` budget without an early
termination — distinct from `MergeRetryOutcome` above, which classifies
the merge-POST retry loop. `Pending` (the last observed CI state was a
transient `pending` / `unknown` / empty value) and `Unreachable` (no
status GET ever produced a state) are both *non-failures*: the runner
emits `done rework_needed`, not `done failed`, so a slow-but-passing PR
or a briefly-unreachable status endpoint is retried rather than
misreported as a real CI failure (#1212). The pure helper
`classify_poll_exhaust` maps the captured `last_state` to this enum; the
binary calls it once after the poll loop.

## CiFailureKind

The kind of a red CI result, as judged by the ci-watcher: a failure of the
*infrastructure* CI ran on versus a failure of the *code* under review.
`Infrastructure` is the runner failing for reasons unrelated to the code — it
ran out of disk, went offline, was cancelled by the system, or hit a system
error. `Code` is a genuine code failure: a failing test, clippy, or build check.

The ci-watcher classifies a red CI result before routing it. An `Infrastructure`
failure is surfaced as the advisory observer-source `infra_blocker`
(`## EventKind`) and escalated for an operator decision — it does **not** route
back to the coder as a budget-consuming rework, because an infra flake is not a
defect the coder can act on and burning the bounded retry budget on it would
orphan a brief whose code is fine (`brief_retry_budget.md`
`INV-InfraBlockerNoBump`). A `Code` failure keeps the existing budget-consuming
rework path. Classification is conservative: only a positive infrastructure
signature diverts a failure off the default `Code` path, so an unrecognised or
genuine code failure is never mis-surfaced as infrastructure.

Distinct from `PollExhaustOutcome`, which classifies why the *poll loop*
exhausted without CI ever concluding (transient pending vs an unreachable status
endpoint); `CiFailureKind` classifies an observed *conclusive* red result.

#### Operational invariants

- INV-agent_contract-typed-event-stream: **Every line an agent emits is parsed as one typed `Event`.** The H1 establishes this: an agent's stdout is the wire format the orchestrator consumes, and the typed `Event` enum (with variants `event`, `tool_call`, `tool_refused`, `message`, `log`, `finding`, `status`, `retry_requested`, `done`) is the canonical decoder. Free-form lines that don't parse to an `Event` are surfaced as decode errors; the orchestrator never silently drops a line.
  [enforced-by: prose-only — runtime decoder in `crates/orchestrator-runtime/src/agent_stream.rs`; behavioural coverage in agent-stream parse tests; retire-when: tier0-event-decoder-newtype — a Rust refactor producing an `Iterator<Item = Result<Event, DecodeError>>` from a raw stdout stream makes the typed-stream invariant structurally unrepresentable as untyped]

- INV-agent_contract-done-guard-terminal-emission: **`DoneGuard` always emits a terminal `Done` event for every Rust role binary.** On normal exit the role calls `emit_done(verdict, ...)`, the guard sees a flag and no-ops on drop. On panic / `?`-bubbled error / abrupt return, `Drop` synthesises `done failed` with `reason: { cause: "unexpected_exit", exit_code: None }`. The substrate always sees a terminal `Done` event for every spawned role; the daemon never has to synthesise generic 'agent exited without done event' verdicts.
  [enforced-by: prose-only — `Drop for DoneGuard` at `crates/agentry-role-runtime/src/trace.rs:121`; behavioural coverage in role-runtime drop-guard tests; retire-when: arch-ban-rust-role-binary-without-done-guard — when a cypher rule can detect a Rust role binary `main` fn that does not construct `DoneGuard`, promote]
- INV-agent_contract-status-event-externally-xadded: **`Status` events are XADDed onto the agent's brief trace stream by an external producer (watchdog, operator CLI, dashboard, external script), not emitted by the agent itself.** The H1 acknowledges this: not every line on the trace stream comes from the agent's stdout. `Status` events come from the watchdog's diagnostic tick; `RetryRequested` events come from the operator CLI / dashboard / external scripts. The agent itself emits `event`, `tool_call`, `tool_refused`, `message`, `log`, `finding`, `done` (with `done_reason`).
  [enforced-by: prose-only — externally-xadded events bypass the agent's stdout and land directly on the trace stream via `redis_io::append_trace`; behavioural coverage in watchdog + operator-cli integration tests; retire-when: never — externally-emitted events are a doctrine boundary, not a transitional state]

- INV-agent_contract-coder-capability-from-prompt-not-settings: **The coder prompt states the coder's capability surface explicitly; a coder session must never derive its capabilities from the mounted settings file.** The coder's real shell surface lives in the per-role `--allowedTools` patterns — the rtk-rewritten read forms (`rtk grep`, `rtk git show` / `rtk git diff`, `rtk read`, `rtk find`, `rtk ls`; `allowed_tools.md` INV-allowed_tools-coder-allowlist-rtk-aligned) — while the mounted settings file deliberately carries no `Bash(*)` wildcard (INV-allowed_tools-coder-settings-no-bash-wildcard). A session that introspects the settings file therefore UNDERESTIMATES its powers, and a session reasoning from that underestimate is one wrong inference away from the self-grant → scope-violation → kill path (the B3b2 v2 death chain, `docs/rca/brf_work_475_b3b2_mission_frame_dispatch.md`). The coder prompt assembly (`build_coder_prompt` / `build_recon_prompt` in `crates/agentry-role-runtime/src/prompt.rs`) therefore MUST: name the sanctioned shell read verbs; state that the workspace already carries every origin head locally as `origin/*` refs (no network git needed or permitted); and state that the mounted settings file is NOT the capability inventory and must never be read or modified. Prompt prose only — the permission surfaces themselves are unchanged (deliberately out of scope per #1760 discovery; `allowed_tools.md` owns them).
  [enforced-by: prose-only — prompt content pinned by role-runtime prompt tests when #1765's prompt paragraph lands; retire-when: never — the prompt-is-the-inventory rule is a doctrine boundary between the permission layer and the session's self-model]
