---
status: draft
code_landing_pr: null
note: >
  Demoted specs/concepts/ -> specs/drafts/ to clear the graph-specs 0.6.0
  context_without_cohesion_unit gate (tail of #1611; same precedent as the
  secret_resolver demotion). drafts/ is gate-ignored per dialect.md.
  Diagnosis: this context owns real behaviour (the git-op-* ship binaries)
  but no type of its own — GitOpDoneGuard is owned by agent_contract.md ## 
  GitOpDoneGuard, Bundle/Brief/Payload by briefing.md. Promote back (with an
  owned cohesion type) or fold the narrative per #1638.
---

# Git operator

The bounded context that owns *ship-pipeline mechanics* — the family of
substrate-side binaries that turn a coder-produced worktree into a
landed PR on the target forge. Distinct from `precommit_callers_gate`
(which runs inside the coder container *before* commit) and from
`reviewer_fence` (which runs inside the reviewer container *after* a
commit lands): this context runs in dedicated `git-op-*` containers
spawned by the orchestrator between the coder and the reviewer.

The runtime lives in `coder_precommit::git_operator` and is exercised
by three thin binaries plus one legacy combined binary:

- `git-op-commit` — stages, commits, emits `done shipped` with
  `{committed, sha, branch}`.
- `git-op-rebase` — fetches `base_branch`, rebases HEAD onto it; on
  conflict aborts cleanly and exits 1 so `GitOpDoneGuard` emits
  `done failed` with the canonical DoneReason shape (cause: unexpected_exit) (brief 192b will refine this
  to a structured `done rework_needed` once #191's loop-back
  vocabulary lands).
- `git-op-push` — pushes the auto-branch and opens a gitea PR; emits
  `done shipped` with `{pushed, pr_number, pr_url}`.
- `git-operator` (legacy combined) — single-binary path retained for
  topologies that haven't migrated to the split shape from brief 190b
  of EPIC #182.

Per EPIC #161 the entire context is Rust — no bash, no shell heredocs;
every step is a typed function call. Per #160 every exit path emits a
terminal `done` event, enforced by `GitOpDoneGuard::Drop`.

The pub-type surface this context publishes is small. `Bundle`, `Brief`
and `Payload` are the on-wire envelope shapes — see the conformist
callout below. `GitOpDoneGuard` and `PrOpened` are wire-protocol types
owned by `agent_contract.md` (the agent stdout protocol publishes
them); the git-operator binaries are the producers and the daemon is
the consumer.

#### Conformist relationship to the briefing envelope

`git_operator::Brief` and `git_operator::Payload` are NOT a duplicate
type system — they are the git-operator's *local deserialisation
schema* for the opaque payload-content of the canonical
`orchestrator_types::Brief` (owned by `briefing.md ## Brief`). The
orchestrator envelope carries `id` plus `payload: serde_json::Value`;
the git-operator binaries decode that opaque value into
`{target_repo, base_branch, pr_title, pr_body, commit_message,
forge_host}` — the field set the ship pipeline needs at this layer.

DDD classification: **Conformist** to the briefing context. The
git-operator adopts the envelope shape (`id`, `payload` field names)
without negotiating with the upstream model, and defines its own
projection of the payload's content for its own internal use. The
relationship is doctrinally sound; the risk it carries is envelope
field-name drift from the canonical shape, fenced separately.

A coexisting typed view of the same payload lives at
`agent_contract.md ## ShipperPayload` for the shipper-runner pathway;
the git-operator's serde stub and the shipper's typed view are
two conformists at different layers, both descending from the same
opaque `briefing.md ## Payload`.

#### Bundle, Brief and Payload H2 ownership

The `Bundle` H2 is `briefing.md ## Bundle` — that spec covers the
single-field stdin envelope every Rust role binary reads, and
explicitly names the git-operator family as the canonical consumer.
The `Brief` and `Payload` H2s are `briefing.md ## Brief` and
`briefing.md ## Payload` — by graph-specs equivalence (concept name
match), the git-operator's structs bind to those H2s. No new H2 is
introduced here for these three identifiers.

#### auto-branch namespace

Every fleet-produced PR lives under the `auto/<brief_id>` branch
namespace. The convention is encoded by
`orchestrator_types::brief::auto_branch` — the single location of
the literal `"auto/"` prefix, fenced by
`arch-ban-auto-branch-literal.cypher` (G6 drain). The git-op layer
re-exports the constructor as `coder_precommit::git_operator::auto_branch`
for the binaries that consume it. The constructor is consumed by
`git-op-commit` (records the branch in its `done shipped` payload)
and `git-op-push` (pushes the branch and uses it as the PR head).

The namespace is invariant — operators reading the trace stream or
the forge identify fleet PRs by the `auto/` prefix; rebasers and
sweepers key off it to find fleet branches. Drift would break those
consumers, so the literal `"auto/"` is fenced to the constructor.

#### Workspace path contract

The container-side workspace path is resolved by
`coder_precommit::git_operator::workspace_path` from the
`GIT_OPERATOR_WORKSPACE` env var (default `/workspace`); the resolved
path must contain a `.git` worktree or the function errors with the
diagnostic "no .git in {s} — coder did not produce a worktree" so the
operator sees the real failure mode rather than a downstream git error.

`GIT_OPERATOR_WORKSPACE` is injected by the spawner into the
git-operator container's environment as part of the ship-pipeline
container contract. **Distinct from the `AGENTRY_*` env bucket** owned
by `configuration.md` — that bucket is the agentry daemon's own
configuration surface, read by the daemon process at startup;
`GIT_OPERATOR_WORKSPACE` is read by the git-operator child binaries
inside their container namespace, not by the daemon. The literal
`GIT_OPERATOR_WORKSPACE` is fenced to `workspace_path` to prevent the
env contract spreading to unrelated call sites.

#### Idempotent git identity

`coder_precommit::git_operator::git_config_idempotent` sets the
substrate git identity to `git-operator@agentry.lab` with display name
`git-operator` on every invocation. The function is idempotent: it
overwrites any prior identity in the workspace's git config so the
container's identity is independent of the coder's prior commits.
Identity strings are fixed — fleet commits are attributed to the
`git-operator` actor in forge UIs and in the audit log; drifting the
identity would break that attribution.

#### TLS / certificate skip doctrine

`git_config_idempotent` also sets `http.sslVerify=false`, and
`open_pull_request` constructs its reqwest client with
`danger_accept_invalid_certs(true)`. Both are deliberate for the
private agency forge whose TLS certificate the substrate containers
do not trust; in a public deployment these would be flipped. The
skip is local to the git-operator context — it does not propagate to
other contexts' HTTPS clients.

#### Gitea PR-open contract

`coder_precommit::git_operator::open_pull_request` posts to
`POST https://{forge_host}/api/v1/repos/{target_repo}/pulls` with the
`{title, body, head, base}` JSON shape gitea expects, authenticates
with `Authorization: token {GITEA_TOKEN}`, times out at 30s, and
parses `{number, html_url}` out of the response. `forge_host`
defaults to `"forge.example.com:3000"` when the brief payload omits
it; production deployments set the field explicitly. `GITEA_TOKEN` is
read from the env at the call site — its absence is a hard error, not
a degrade-open.

The resulting `PrOpened { pr_number, pr_url }` is the wire shape
owned by `agent_contract.md ## PrOpened`; this context produces it
and the daemon consumes it.

#### Rebase conflict reporting

On clean rebase, `rebase_onto` returns `Ok(())`. On conflict it
captures the conflicting paths via `git diff --name-only
--diff-filter=U`, joins them into a `≤1024`-byte truncated string,
runs `git rebase --abort` to leave the worktree clean, and returns
`Err` carrying `"rebase conflict in N file(s): <paths>"`. The caller
(today: `git-op-rebase`) exits with that error so the
`GitOpDoneGuard` emits `done failed` with `unexpected_exit`. The
worktree is always left in a non-rebase state — the abort is
non-optional.

#### Done-event emission

Every binary in the family constructs a `GitOpDoneGuard` (owned by
`agent_contract.md`) at the top of `run()` with `emitted: false` and
sets `emitted: true` after emitting its terminal `done shipped`. Any
unwound path — `?`-bubbled error, panic, abrupt return — triggers
`Drop`'s synthesised `done failed` carrying the canonical DoneReason shape from agent_contract.md ## DoneReason (`{cause: "unexpected_exit"}`), preserving the wire invariant that the orchestrator
never sees a silent exit.

The `emit_event` and `emit_event_to` helpers wrap NDJSON serialisation
and inject an RFC3339 `at` timestamp when the caller did not supply
one, so every event in the stream is comparable.
