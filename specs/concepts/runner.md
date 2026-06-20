# Runner

The bounded context that owns *agentry as action-runner*. The engine
executes message graphs; the Commandant authors them. Roles, workflow
topologies, and the workflow vocabulary are the three classes of catalog
the runner consumes at dispatch time. This concept doc records the surface
introduced by EPIC #182 brief A (#183): an operator-facing CLI for the
team catalog, an atomic register primitive, and a dispatch-time
validation hook.

The catalog has three classes. *Roles* are engine-seeded — the inline
literals in `crates/orchestrator-runtime/src/seed.rs` register every
`AgentRole` the runtime knows how to spawn. *Workflows* (`TeamTopology`
records) cohabit two seed sources: engine-seeded literals also from
`seed.rs`, and Commandant-authored topologies registered through the
`orchestrator team register` CLI. Both write to the same Redis key
namespace (`agentry:team:<name>:v<version>`); a future migration is
per-topology and lazy. *Vocabulary* — the field set of `TeamTopology`,
`MessageEdge`, and `AgentRole` — is engine-defined and evolves only
additively: new fields land as optional with serde defaults, and strict
deserialization (`#[serde(deny_unknown_fields)]`) rejects typos or
unknown keys at parse time.

Operators interact with the team catalog through `orchestrator team
{list,show,register,validate}` (see `crates/orchestrator-runtime/src/cli_teams.rs`).
`list` prints one `{"name":"…","version":N}` JSON object per registered
team (NDJSON). `show <name> <version>` pretty-prints the full
`TeamTopology`. `register <file>` parses a `TeamTopology` JSON file under
strict serde, fetches the role registry, runs `team_validator::validate`,
and on a clean pass calls `register_team_strict` to write the body
atomically — the SET is `NX`, so a second register at the same
`(name, version)` reports `already_exists` without overwriting the first
writer's body. `validate <file>` runs the same parse-and-validate
pipeline but never persists; it prints `{"valid":true}` or
`{"valid":false,"violations":[…]}`.

The validator runs the six checks listed in
`specs/concepts/validation.md` — vocabulary integrity (parse-time, by
serde's `deny_unknown_fields`), type integrity, reference integrity,
topological integrity, acyclicity, and single-terminal — at two trigger
points. The CLI runs them at register time so the operator gets
immediate feedback before the body lands in Redis. The daemon runs them
at dispatch time, after `redis_io::fetch_team` and before any role
spawn, so a topology that was malformed at write time (or whose role
registry has since changed under it) is rejected with a structured
`team_validation_failed` trace event and an `Error::Config` that
short-circuits the brief without spawning anything.

Cohabitation between Rust-source seed and CLI-register is intentional.
`save_team` overwrites — it is idempotent and used by `seed.rs` to
re-publish the engine-seeded topologies on every `orchestrator seed`.
`register_team_strict` is first-writer-wins — operators cannot
accidentally clobber an existing topology by re-running their register
command, and the engine's seeded topologies cannot accidentally clobber
an operator's freshly-authored one. The same key namespace means the
daemon's `fetch_team` does not need to know which path wrote the entry.

One open question is deliberately deferred. Inline workflow definitions
inside a brief payload (the brief carries its own ad-hoc topology rather
than naming a registered one) are not supported in this surface; today
every brief names a `(team_name, version)` already in the catalog.
Per-target-repo workflow variability is tracked on its own brief
(#189). Both will land as additive vocabulary changes once the runner
primitive proves out.

The role-runner is also the in-sandbox enforcement point for a permit's
`fs:write` scope. A role binary wraps the untrusted `claude` child and,
on every `assistant` `tool_use` line of the stream-json output, calls
`scope_violation` to translate the claude shape (PascalCase tool name,
target under `input.file_path`) into the lowercased-name + `{"path":…}`
shape that `check_permit_scope` (see `specs/concepts/permits.md`)
resolves, then delegates the scope decision to that single canonical
resolver. The FIRST `tool_use` whose target falls outside the permit's
`fs:write` scope records a `tool_refused` and kills the child inline —
no host `podman-stop` round-trip — so the run terminates on the
non-success wait path with the refusal already on the terminal `done`
(the RFC #722 R1 latency contract). Tool-NAME bounding stays with
`claude --allowedTools`, which cannot express a path scope; the host
permit broker keeps enforcing the same scope on brokered `tool_call`
events as defense-in-depth. The coder role-runner sets the process-global
permit at startup (from the bundle's `/permit`) so both its `.coder` and
`.self-review` claude streams are enforced; wiring the remaining role
mains is tracked separately (#724b).

The kill is BOUNDED and the terminal reason is FAITHFUL (#1761, from the
B3b2 v2 18-minute zombie — `docs/rca/brf_work_475_b3b2_mission_frame_dispatch.md`
v2 section). Bounded: the inline kill escalates SIGTERM → SIGKILL on the
child's process group after a short grace window; the runner never waits
unbounded on a child it has condemned — a condemned child still alive
after the grace window is killed hard and the wait completes within
seconds, not minutes. Faithful: a run that terminates because of a scope
violation carries a refusal-specific terminal cause (`scope_violation`,
with the refused tool name and target in `detail`) — never the generic
`claude_failed`. And `claude_failed` itself carries a NON-EMPTY `detail`
(the stderr tail / spawn error of the dead child): an empty-detail
terminal reason is an invariant violation, because the failure ledger
classifies by cause+detail and an empty detail is what produced its 38%
`unknown` class.

## RegisterOutcome

The result of a strict register. `Registered` means the SET succeeded and
this call's body is now the canonical body at
`agentry:team:<name>:v<version>`. `AlreadyExists` means a body was
already present at that key and was left untouched — the caller did not
win the race. Returned by `redis_io::register_team_strict`; the CLI maps
`AlreadyExists` to a non-zero exit so duplicate-register attempts are
visible in shell pipelines.

## SelfReviewClassification

Pure classifier for the `unapplied` set surfaced by the coder's
self-review claude call when `all_applied=false`. Two variants:
`Disagreement(Vec<DisagreementSummary>)` when EVERY entry in `unapplied`
carries both `applied_form` AND `rationale` non-empty (the coder is
flagging deliberate divergence from the literal verb wording, not a
failure); and `BareFailure` when at least one entry is missing
applied_form or rationale (the existing `self_review_unapplied` Failed
path — emit findings + Done with cause `self_review_unapplied`).

`classify_self_review_unapplied` is the pure helper that produces the
classification AND assigns each entry's `DisagreementLane` based on
`UnappliedVerb.spec_ref` presence (non-null → `GroundedSelfAdjudication`;
null → `Park`). The runner consumes the `Disagreement` variant via
`handle_self_review_disagreement`, which routes based on lane:
- **All lane-1**: emits `Done(Shipped)` with cause `self_review_lane_1`,
  carrying the records in `DoneReason.disagreements` for reviewer-tier
  post-hoc verification (#1741b). No captain park.
- **Any lane-2**: emits `Done(Failed)` with cause `self_review_disagreed`,
  picked up by the daemon translator and lifted into
  `BriefEvent::CoderDisagreed`. Existing park semantics preserved
  byte-for-byte.

Pure so the I/O (emit_event, emit_done, emit_finding) stays in the runner
and the decision is independently testable. Empty `unapplied` is
`BareFailure` by construction — there is nothing to disagree about.

## BriefContext

The parsed, role-local view of a startup bundle as the coder runner
consumes it: `brief_id`, `base_branch`, `issue_title`, `issue_body`,
`acceptance`, derived `branch` (`auto/<brief_id>`), `topology_name`,
prebuilt `rework_banner`, the harvested `blocker_findings`, and
`allowed_tools` propagated from the permit. Runner-bundle input-side
shape — built by `parse_brief_context` once at the top of `run()` so
subsequent prompt assembly, topology gating, and exitpoint-phase steps
share the same materialised context rather than re-walking JSON pointers
per call site. Distinct from the agent-contract output-side shapes
(`DoneGuard`, `EventVerdict`, etc.) that travel on the NDJSON wire.

Owned by `src/bundle.rs` (per .audits/agentry-role-runtime/03-rfc.md
§ D1 cluster B + § D5 spec delta).

## PriorFinding

A reviewer-emitted blocker harvested from the bundle's
`team_context.messages[].payload.findings[]` and reshaped into the small
triple the coder runner needs at prompt-build time: `message`,
`prohibitions`, `requirements`. Constructed by `collect_blocker_findings`
and consumed by `build_rework_banner` to compose the rework injection
banner that prefaces a re-iteration of the brief. Strictly an internal
input-side shape — no on-wire form, no daemon-side counterpart. Lives in
`src/bundle.rs` alongside the other parsed-bundle types.

## CommitDisagreementOutcome

Result of `commit_disagreement_work`, the pre-park commit step on the
coder runner's `Disagreement` arm. The helper exists so captain decide
accept hands downstream roles a workspace whose
`git diff origin/<base>...HEAD` is non-empty: without it the staged
index would be left dangling and reviewer-claude downstream would abort
with `cause: empty_diff`.

Two `Ok` variants, structurally distinct so the caller emits separate
events: `Committed(sha)` when a marker commit landed (staged work was
present, captured by a `git diff --cached --quiet` probe returning exit
1), and `NothingStaged` when the probe returned exit 0 (the
classification fired but the model did not actually stage any work).
`Err(detail)` is reserved for genuine git failures (spawn error,
non-repo workspace, commit failure with staged work). The empty-index
case is benign and must not surface as a warn event — and an
`--allow-empty` commit is doctrine-forbidden because it would still
produce an empty HEAD diff downstream while polluting history with a
marker that adds nothing. The push step itself is not part of this
concept; the shipper-runner handles it post-accept.

## CommitAndPushOutcome

Result of `commit_and_push_v1`, the v1+ exitpoint of the
git-remote-as-bus handoff (#1392) — the publish side of the **per-node
materialization path** (the multi-host execution model for #740 / #728:
a `GitClone` workspace source — `provisioning.md ## VolumeSource` —
realised independently per node). When a brief's roles materialize
independently per node instead of sharing one host
worktree, a downstream role is born at `origin/<base>` with none of the
coder's edits, so on such a topology (`is_v1_plus_topology`) the coder
MUST publish its work to the brief-owned `auto/<brief_id>` branch on
origin — the shared "bus" downstream roles fetch from — or the diff is
empty and reviewer-claude aborts `cause: empty_diff_after_retry`. On the
single-host today path (the podman backend binds one shared per-brief
worktree) every role sees the same worktree, so the coder's local commit
is already visible downstream and no publish is required;
`commit_and_push_v1` is gated to v1+ topologies for exactly that reason. The helper stages
(`git add -A`), commits, and pushes the current commit via a
`HEAD:auto/<brief_id>` refspec with the same safe push the
disagreement-park path uses (`--force-with-lease` + `http.sslVerify=false`,
branch via the `auto_branch` constructor).

Two `Ok` variants, structurally distinct so the caller emits separate
events: `Pushed` when a commit was created and pushed, and
`NothingToCommit` when `git add -A` left nothing staged (a `git diff
--cached --quiet` probe returning exit 0) — the coder produced no
edits, which the caller surfaces rather than reporting a publish.
`Err(detail)` is reserved for genuine git failures (spawn error, add,
commit, or push failure).

## DiffPollOutcome

Outcome of `poll_diff_until_nonempty`, the reviewer-claude diff read.
reviewer-claude reads `git diff origin/<base>...HEAD` within ~14s of
container spawn — sometimes before the shared brief worktree's HEAD has
settled onto the committed branch (the pre-park commit from
`CommitDisagreementOutcome` lands locally, but the worktree's view of it
can lag a parallel reviewer-mechanical that reads later). A single empty
read is therefore not proof of a no-op; the helper polls the diff up to
`max_attempts` times, sleeping `interval` between attempts, returning as
soon as a non-empty diff appears.

Two `Ok` variants: `Found { bytes, attempts }` when a non-empty diff was
observed (carrying the 1-based attempt count so the runner can emit a
"diff materialized after retry" event when `attempts > 1`), and
`EmptyAfterRetries { attempts }` when every attempt returned empty — a
genuine no-op the runner surfaces as Done with cause
`empty_diff_after_retry` (distinct from the legacy `empty_diff` so the
race kills and the true no-ops are separable in trace analytics). A
`fetch` error short-circuits without retrying (the runner surfaces it as
`git_diff_failed`) because an error is categorically different from an
empty diff. Pure over an injected `fetch` closure so the retry logic is
testable without a live worktree.

#### Operational invariants

- INV-runner-three-class-catalog: **The catalog has exactly three classes: Roles, Workflows, Vocabulary.** Per H1: Roles are engine-seeded inline literals; Workflows (`TeamTopology` records) cohabit engine-seeded + Commandant-authored sources; Vocabulary (field sets of `TeamTopology`, `MessageEdge`, `AgentRole`) is engine-defined.
  [enforced-by: prose-only — three-class boundary is reflected in the seed.rs + cli_teams.rs surface split; behavioural coverage in catalog-walk integration tests; retire-when: never — the three-class taxonomy is doctrine, not transitional]

- INV-runner-vocabulary-additive-only: **Vocabulary evolves only additively: new fields land as optional with serde defaults.** Per H1: a topology committed today MUST continue to parse against tomorrow's vocabulary; required-field additions would break in-flight topologies. Field removal is a separate migration ceremony.
  [enforced-by: prose-only — every new field on `TeamTopology` / `MessageEdge` / `AgentRole` carries `#[serde(default)]` or `Option<...>`; behavioural coverage in topology-round-trip tests across versions; retire-when: arch-ban-required-vocabulary-field-addition — when a cypher rule can detect a new non-`Option`/non-`#[serde(default)]` field on the vocabulary types, promote]

- INV-runner-deny-unknown-fields: **Strict deserialization (`#[serde(deny_unknown_fields)]`) rejects typos or unknown keys at parse time.** Per H1: this catches Commandant-authored topology typos synchronously rather than letting them silently disable behaviour at runtime.
  [enforced-by: prose-only — `#[serde(deny_unknown_fields)]` attribute on the vocabulary structs; behavioural coverage in topology-parse-rejection tests; retire-when: never — deny-unknown-fields is the structural fence against typo drift]
