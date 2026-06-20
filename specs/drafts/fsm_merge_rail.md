---
status: draft
code_landing_pr: null
note: >
  Demoted specs/concepts/ -> specs/drafts/ to clear the graph-specs 0.6.0
  context_without_cohesion_unit gate (tail of #1611). drafts/ is gate-ignored
  per dialect.md. Diagnosis: unfinished — fsm_merge_status.rs exports only two
  pub const (BRIEF_FSM_SHIPPED_CONTEXT, CI_WATCHER_NODE_NAME); the projector
  behaviour is real but has no owning type. Introduce the projector type and
  promote back in the same PR that lands it, per #1641.
---

# FSM merge rail

> Status: **ratified**. Code landing PR: this PR (`guard/fsm-merge-rail`).
> Production module: `crates/orchestrator-runtime/src/fsm_merge_status.rs`.
> Wired into `daemon::boot` (boot-time branch-protection assertion) and
> `lifecycle_driver::projector_task` (per-transition status POST).

The bounded context that owns *the external enforcement layer that
makes "brief FSM ended in Failed AND PR merged onto develop"
structurally impossible*. The lifecycle FSM
(`brief_lifecycle.md`) is internal Redis state; this concept is the
projection of that state onto Gitea commit-status + branch-protection
so the forge's merge endpoint physically refuses a merge whose brief
the FSM did not bless.

The rail closes a wedge surface that the 2026-05-24 audit found in 14
historical briefs: each had FSM terminal `Failed` but the
`auto/<brief_id>` PR landed via either the operator clicking merge in
the UI or via ci-watcher-runner racing the failure. Distinct from
`brief_lifecycle.md` (which specifies the pure FSM transition table)
and from `brief_state_stream.md` (which specifies the Redis substrate
behind the FSM): this concept specifies the *external mirror* of those
two, expressed via Gitea APIs. No pub types are exported by this
concept — the rail's contract is pub fns and pub consts only,
which `specs/dialect.md` parses as code-internal rather than as
concept-equivalence anchors.

#### The invariant

For every commit on a `auto/<brief_id>` branch that lands on
`develop` of `yg/agentry`, the brief's FSM must have transitioned to
a state where the rail emitted `success` for the brief-fsm-shipped
status context, **and** that emission must not have been superseded
by a later `failure` emission before the merge call. Operationally:

- ci-watcher-runner's merge call (`ci_watcher_runner.rs:359` — sole
  forge-merge caller, enforced by
  `.cfdb/queries/arch-ban-role-merge-not-ci-watcher.cypher`) is
  HTTP-gated on the commit status.
- Operator UI merge button is greyed when the status is `pending` or
  `failure`. (Gitea defaults absent context to pending.)
- Both gates derive from the same Gitea branch-protection setting; the
  daemon asserts that setting idempotently at boot.

**MVP scope.** The branch-protection assertion targets only the pair
`("yg/agentry", "develop")`. Briefs whose `target_repo` is any other
repo (e.g. `yg/glean`, `yg/qbot-core`) receive status POSTs from the
publisher but no corresponding branch-protection assertion, so the
invariant does not hold for those repos until the protection is
manually configured or `forge.protected_repos` is added to the config
schema. The wedge audit found 14 wedged briefs, 11 of which were
against `yg/agentry`; expansion to other repos is a follow-up.

#### `BRIEF_FSM_SHIPPED_CONTEXT`

The Gitea commit-status context name the rail publishes against.
Constant in `fsm_merge_status.rs`. Hardcoded as the literal string
`"brief-fsm-shipped"`. The branch-protection assertion writes this
exact string into `status_check_contexts`; a smoke test
(`fsm_merge_status_skip.rs::brief_fsm_shipped_context_constant_is_stable`)
pins the constant so a silent rename fails CI before it silently
disables the rail.

#### `CI_WATCHER_NODE_NAME`

The FSM node-id of the ci-watcher role. The rail emits `success` only
when the FSM transitions INTO this node — all prior gates (shipper PR
creation, ac-verifier pass, reviewer verdicts, CI green) have cleared
by definition of the FSM reaching here per the
`brief_lifecycle.md` DAG walker rules. Constant
`CI_WATCHER_NODE_NAME = "ci-watcher-agentry"` anchored on
`seed/roles/ci-watcher-agentry-v1.json` `name` field; a smoke test
(`fsm_merge_status_skip.rs::ci_watcher_node_name_constant_matches_seed_role`)
pins it so a seed rename surfaces as a test failure rather than as
silent rail breakage.

#### `publish_fsm_status`

The publisher. Called from `lifecycle_driver::projector_task` after
every successful FSM `write_state_record`. Given a brief's id, its current
`BriefState`, and (when a forge is configured) the forge handle, it publishes the
mapped commit-status context for that brief, best-effort (no return value).

State-to-status mapping (the only mapping rule the rail enforces):

| FSM state | Published context state |
| --- | --- |
| `Walking { node_id == CI_WATCHER_NODE_NAME, .. }` with PR resolvable | `success` |
| `Failed { .. }` with PR resolvable, brief is NOT a chained child | `failure` |
| `Failed { .. }` on a chained child (`parent_brief` set) | not posted — the parent's earned status stands |
| All other states OR no PR number resolvable | not posted (Gitea treats absent → pending → denied) |

A "PR resolvable" state has either a `RunData::PrTracking` carrying
the PR number on the FSM state, or a `payload.pr_number` field on the
brief body (replayed / rebaser briefs). A brief that fails BEFORE the
shipper runs (e.g. during coder or reviewer) has no PR, so no status
POST is meaningful — the publisher silently skips. This is safe by
construction: with no PR there is nothing to merge, so there is
nothing for the rail to deny.

**Chained-child failure guard (#1852).** A chained child brief (one
whose `parent_brief` is set — e.g. the PR-rebaser child a ci-watcher
chain-triggers) resolves its `payload.pr_number` to the PARENT's PR.
Publishing `failure` for such a child overwrites, on the same head, a
`success` the parent legitimately earned — the brf_rebaser/PR #1851
wedge: parent shipped and rail-stamped success 17:48:16; its rebaser
child failed `git_push_failed` 17:48:48 and the publisher clobbered the
context to `failure`, leaving a green, mergeable PR mechanically
unmergeable. A child's terminal failure is an event about the CHILD's
work (the rebase attempt), never a verdict about the parent's diff —
the rail publishes nothing for it. A chained child's `success` leg
(reaching a CI-watch node on the parent's PR after a successful rebase)
remains publishable: that is the path by which a rebased head re-earns
the context (#1799). The re-watch leg is realized by the rebaser
topology carrying a CI-watch node downstream of the rebaser role: the
rebaser's successful-rebase handoff (`agent_contract.md
## RebaseOutcome`, the successful-rebase handoff paragraph) feeds the
watcher the parent's `pr_number` + the new `head_sha`; the FSM walking
into the watch node publishes `success` for the new head, and the
watcher's merge loop lands the PR. The leg is single-shot — the
rebaser-topology watcher never chain-triggers a second rebaser.

The publisher is **best-effort**: any Redis miss, parse error, missing
PR number, absent forge config, missing `GITEA_TOKEN`, or forge HTTP
failure logs at warn/debug and returns without panicking. The rail's
default-deny semantic (Gitea treats absent context as pending = merge
denied) keeps the system safe under publisher failure — a stale or
missing status grays out the merge button rather than enabling it.

The publisher resolves the commit SHA for the status POST by:

1. Using `RunData::PrTracking { head_sha }` from the FSM state when
   non-empty.
2. Falling back to `GET /repos/{repo}/pulls/{n}` `.head.sha` from the
   forge when the FSM-carried head_sha is empty.

The fallback is load-bearing: the shipper-side HEAD-SHA capture is
incomplete on develop (the `brief #535` partial-ship), so the rail
must self-heal against a stale `head_sha` field rather than depend on
that fix landing first.

The publisher MUST be invoked detached from the FSM driver call frame
— `apply_ok_transition` and `apply_err_transition` spawn it via
`tokio::spawn`, never `.await` it inline. The rail is
eventually-consistent observability; the FSM is the canonical
lifecycle authority and MUST NOT be gated on forge availability.
Enforced by
`.cfdb/queries/arch-ban-blocking-forge-http-in-apply-ok-transition.cypher`;
behavior-anchored by
`crates/orchestrator-runtime/tests/groups/lifecycle_fsm/fsm_hot_path_detached_smoke.rs`.

#### `assert_brief_fsm_shipped_context`

The branch-protection bootstrap. Called once at daemon boot, after
the signing key loads and before the executor is wired. Given the forge config, it asserts the
branch-protection required-status context exists, failing loud on error.
Operates on a hardcoded `(PROTECTED_TARGET_REPO, PROTECTED_BRANCH) =
("yg/agentry", "develop")` for the MVP. Idempotent:

- GET existing protection on the branch.
- 404 → POST a new protection with `enable_status_check = true` and
  `status_check_contexts = [BRIEF_FSM_SHIPPED_CONTEXT]`.
- 2xx → if the response's `status_check_contexts` already includes
  the context AND `enable_status_check` is true, no-op. Else PATCH
  to merge the context into the existing list and set the flag true.

Any forge error logs at warn and returns Ok — the daemon must still
boot. Boot-blocking would invert the safety story: a daemon that
refuses to come up after a transient forge blip cannot serve any
briefs at all, while a daemon that comes up with the rail temporarily
blind still leaves the branch protection in place from the previous
boot, so the rail is degraded but not absent.

Expansion to additional `target_repos` is a future configuration
change (`forge.protected_repos: Vec<String>`); the MVP targets only
the agentry-self-host repo because that is the only repo whose briefs
the daemon currently dispatches at scale.

#### Captain-direct blessing

The invariant above is scoped to `auto/<brief_id>` heads, but the
branch-protection mechanism that enforces it is branch-wide: Gitea
requires the context on EVERY PR into the protected branch, and the
FSM publisher only emits for briefs walking the FSM. A captain-direct
PR (doctrine / spec / docs from a `work/*` or `fix/*` branch) therefore
had the context permanently absent (= pending = blocked), forcing admin
`force_merge` — which bypasses the real CI contexts too (#1829; proof:
PR #1828, all real checks green, merge HTTP 405).

The blessing reconciles the over-enforcement without weakening the
`auto/*` invariant. Three additions in `fsm_merge_status.rs` (landed
PR #1845):

- `is_captain_direct_head(head_branch: &str) -> bool` — pure
  classification: blessable iff non-empty and NOT prefixed `auto/`.
  The `"auto/"` literal is detection-only (allowlisted by
  `arch-ban-auto-branch-literal.cypher`); construction stays with
  `orchestrator_types::brief::auto_branch`.
- `captain_direct_status_payload() -> Value` — pure builder for the
  synthetic status: `state = "success"`,
  `context = BRIEF_FSM_SHIPPED_CONTEXT`, description
  `"captain-direct (no brief FSM governs this head)"` so audit tooling
  distinguishes synthetic blessings from FSM-transition emissions.
- `run_captain_direct_blesser(forge: ForgeConfig)` — background loop
  spawned from daemon boot (`brief_sequencer::boot`), 300 s interval
  (`BLESSING_INTERVAL_SECONDS`): each pass lists open PRs targeting
  the protected branch, skips `auto/*` heads, POSTs the blessing to
  the rest. Best-effort with the publisher's never-block discipline.

The daemon remains the SOLE PUBLISHER PROCESS of the context: there is
no CLI verb, no second binary, no operator-invoked spoof path. For
`auto/*` heads the FSM transition remains the only emission source —
the blesser refuses them by construction.

#### Distinct from

- `brief_lifecycle.md` — the pure FSM transition table. This concept
  consumes the FSM's states; it does not redefine them.
- `brief_state_stream.md` — the Redis substrate behind the FSM. This
  concept reads the FSM state via the projector's existing
  `verdict_conn`; it does not introduce a new stream or persistence
  layer.
- `reviewer_fence.md` — fence rules the reviewer enforces in
  pre-commit on the coder's branch. The rail enforces in
  post-pre-commit, at the merge endpoint on develop, against ALL
  paths to merge (not only the reviewer's local enforcement).
- `precommit_callers_gate.md` — pre-commit caller enforcement is
  *internal* to a brief's workflow; this concept is *external*
  enforcement at the forge boundary.
