# Dogfood protocol — dispatching briefs into agentry-self-host-v0

This document describes how to plan, dispatch, observe, and respond to
briefs after the cutoff (PR #8 merged on `yg/agentry`). Before the
cutoff, none of this applies — change agentry directly via feature
branches + PRs.

## When it applies

After PR #8 merges on `yg/agentry`, the `agentry-self-host-v0` team is
live and the no-direct-commit rule takes effect. Verify:

```bash
curl -sk https://agency.lab:3000/api/v1/repos/yg/agentry/pulls/8 \
    -H "Authorization: token $(keepassxc-cli show -sa Password --no-password \
        -k ~/agent-zero/key/claude.key ~/agent-zero/claude.kdbx 'gitea/agency.lab')" \
    | jq '{state, merged}'
```

If `merged: true`: you cannot commit to `yg/agentry` directly. Dispatch
a brief.

## The team shape (v0, current)

```
coder-claude-agentry
      │
      ▼
reviewer-mechanical-agentry  (cargo fmt --check / clippy / test — machine truth)
      │
      ▼
reviewer-claude-agentry      (LLM review — scope-guarded; verb-completeness)
      │
      ▼
shipper-agentry              (git push + POST /pulls)
      │
      ▼
ci-watcher-agentry           (polls forge CI; auto-merge on green, fail on red)
```

Sequential scheduler (DAG scheduler in issue #13 will enable parallel
sibling execution). `max_retries=2`; both reviewers list the coder as
their rework-target upstream in `message_graph`. A Blocker finding from
either reviewer rewinds to the coder, bounded by the retry budget.

- **coder-claude-agentry** — workspace is a git worktree off a shared
  bare clone at `auto/<brief_id>`, forked from `base_branch`. Calls
  `claude -p` with the issue body + acceptance. Exitpoint runs `cargo
  fmt --all`, then the brief's `acceptance` self-check, then a
  pre-commit self-review (LLM checks verb-completeness on the staged
  diff — emits blocker findings via `emit_finding_model` if any
  declared verb is unapplied), then commits. Does NOT push.
- **reviewer-mechanical-agentry** — read-only workspace, re-runs the
  brief's `acceptance` in isolated `CARGO_TARGET_DIR`. Emits `Shipped`
  on green; `ReworkNeeded` on red with a Blocker tagged `Mechanical{tool,category}`.
- **reviewer-claude-agentry** — read-only workspace, git-diffs against
  `base_branch`, prompts `claude -p` for a JSON array of findings.
  Prompt includes a "Scope guardrail" clause (only flag changes IN the
  diff; pre-existing drift → at most one warn, never block) and a
  "Verb-completeness check" clause (unapplied declared verbs are
  blockers). Emits `Shipped` when claude returns `[]`; `ReworkNeeded`
  per-finding `Model{reviewer_agent_id}` entries when any blocker
  present. Does NOT duplicate mechanical-reviewer scope (fmt/clippy/test).
- **shipper-agentry** — `git push -u origin HEAD:<branch>`,
  `POST /api/v1/repos/.../pulls`. Emits the PR URL, number, and head SHA
  as a Message addressed to `ci-watcher-agentry`. Does not merge.
- **ci-watcher-agentry** — reads the shipper's Message, polls
  `GET /commits/<head_sha>/status` every ~15s. On `state=success` POSTs
  the merge endpoint and emits `Shipped`. On `state=failure|error`
  emits `Failed` with the failing context. On wall-clock timeout the
  daemon tears the container down.

### Reviewer vs CI responsibility

The `reviewer-mechanical-agentry` role runs the per-brief acceptance
command in an isolated `CARGO_TARGET_DIR`. Acceptance SHOULD be limited
to fast, deterministic, per-workspace checks — `cargo fmt --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test
--workspace`.

`scripts/arch-check.sh` is a **CI-only** gate. `cfdb` and `graph-specs`
are *insight tools* used by the main session to author briefs
(`/discover`, `/prescribe`, `specs/concepts/*` drafts) — they inform
architecture decisions before a brief is dispatched. They never belong
in a per-brief container: containers are short-lived and single-purpose,
paying the install cost per brief is wrong, and the tools' role is
analysis rather than enforcement.

CI on the forge has `cfdb` + `graph-specs` pre-warmed. If a brief lands
an arch-check regression, the brief's PR fails CI before merge — that's
the second line of defence.

Reviewer latency matters more than reviewer coverage.

Historical reference: #9 (ci-watcher auto-merge), #10 (bare-clone +
git-worktree), #11 (rework loop), #12 (LLM reviewer) have all shipped.
#13 (DAG scheduler + concurrent briefs) remains open — the current
scheduler is sequential.

## Reviewer design — LLM prompts, not AST parsers

Intent-vs-diff checks belong in claude prompts, not Rust type systems.
The pipeline relies on two layered LLM passes to verify that a brief's
declared verbs all landed:

- **Coder pre-commit self-review** (in `CODER_CLAUDE_AGENTRY_EXITPOINT`
  in `seed.rs`) — before the coder commits, claude inspects the issue
  body and the staged diff. If any declared verb is unapplied, claude
  emits a blocker finding via `emit_finding_model` and the role exits
  `failed`. Cheap pre-filter; first line of defence.
- **Reviewer-claude verb-completeness + scope guardrail** (in
  `REVIEWER_CLAUDE_AGENTRY_SCRIPT` prompt) — the reviewer prompt
  explicitly instructs claude to (a) ONLY flag changes INSIDE the diff
  (pre-existing concerns → at most one warn, never block) and (b) check
  that every CREATE/UPDATE/REPLACE/DELETE/MOVE verb in the task body
  landed in the diff (unapplied verbs are blockers). Backstop.

Both are bash + prompt edits in existing string literals. No Rust type
additions, no AST parsing of verbs, no compile-time enforcement. LLMs
read free-text intent and diffs; that is literally what they are good
at. Reach for prompt engineering before reaching for types.

## Planning a brief

Before writing the payload:

1. **Read the forge issue** (`mcp__forge__forge_get_issue` or via
   browser). Know the acceptance criteria by heart.
2. **Read the affected source files.** Don't rely on the issue body
   alone — it can drift from the code.
3. **Query cfdb** for the affected symbols:
   ```bash
   cd /var/mnt/workspaces/agentry
   cfdb extract --workspace . --db /tmp/cfdb-agentry --keyspace agentry
   cfdb query --db /tmp/cfdb-agentry --keyspace agentry \
       'MATCH (i:Item) WHERE i.qname =~ ".*<symbol>.*" RETURN i.qname, i.kind, i.source_file LIMIT 20'
   ```
4. **Read the relevant spec files**: `specs/concepts/<context>.md` for
   every concept the brief would touch. If the spec is missing a
   concept the brief would add, update the spec in the same brief. If
   the spec disagrees with the code, file a precursor reconciliation
   brief first.
5. **Structure transformations with verbs.** Each verb names ONE
   transformation by its INTENT and the surface CONCEPT it touches, and
   cites the spec that mandates it — NEVER a file:line and NEVER an
   expression (per CLAUDE.md ## Brief discipline ### The brief idiom):
   - `CREATE <surface / concept>` — a concept the spec introduces
   - `UPDATE <surface / concept>` — change an existing concept
   - `REPLACE <surface / concept>` — wholesale swap of a concept
   - `DELETE <surface / concept>` — remove a concept
   - `MOVE <surface / concept>` — relocate a concept without semantic change

   The verb pins WHAT and WHY; the coder reads `/workspace` as ground
   truth and owns WHERE (file:line) and HOW (the expression). A verb that
   names a file:line or writes a body has dropped to **code altitude** —
   the Captain coding through a typewriter named coder, which ships the
   Captain's errors verbatim. The Captain is spec side, the coder is
   implementation side; both own their side.

   Free-form instructions ("clean up this module", "refactor as needed")
   are forbidden — they give the coder too much latitude and make the
   mechanical reviewer's acceptance command the only real spec.
   - Per CLAUDE.md ## Brief discipline ### Spec-cited verbs, every verb
     must end with `(per <spec>.md ## <section>)`. Invented verbs are
     refused.
   - Per `docs/brief-anchors.md ## Cfdb / contract anchors`, every contract
     anchor must resolve to an existing cfdb item. Anchoring on the new qname
     the brief creates is rejected by daemon intake.
   - Per `docs/brief-anchors.md ## Quality-sensitive verb-narrowing`, briefs
     targeting captain CLI / daemon / freshness / reviewer / fence / infra MUST
     pre-narrow design surface (return types, loop semantics, regex anchoring,
     pub justification). Reviewer-claude will reject otherwise per #918
     three-strikes rule.

## Topology selection for big Rust projects

For briefs targeting big Rust projects (workspace with many crates,
where running cargo workspace-wide blows the brief budget), use the
agentry-bugfix-v0 topology and quality-mech acceptance:

```
topology: { name: "agentry-bugfix-v0", version: 1 }
payload.acceptance: "cargo run -p quality-fast --bin quality-mech --release --quiet && bash scripts/arch-check.sh"
```

Why agentry-bugfix-v0:
- 4-role linear pipeline (coder → reviewer-mechanical → shipper → ci-watcher); no LLM verifier ensemble
- Per-brief LLM container count: 1 (coder), down from 5 in agentry-self-host-v0 (1 coder + 3 ac-verifiers + 1 reviewer-claude)
- reviewer-mechanical (Rust binary) runs the brief's acceptance command in an isolated CARGO_TARGET_DIR=/tmp/review-target as the cargo correctness gate

Why quality-mech:
- Scopes cargo clippy + cargo test to changed crates plus their reverse-dep closure (computed via cargo metadata)
- Falls back to full workspace on root-level changes (Cargo.toml / Cargo.lock / rust-toolchain.toml) — no scope-cheating soft fence
- sccache covers cold-start; on warm cache the scoped pair runs an order of magnitude faster than `cargo clippy --workspace --all-targets && cargo test --workspace`

When to NOT use this combination:
- Briefs touching FSM logic, lifecycle, or other cross-context invariants where the LLM ensemble's cross-checking adds real safety. Use agentry-self-host-v0 for those.
- Briefs where the workspace is small enough that workspace-wide cargo fits the budget — quality-mech adds metadata-walking overhead with no gain.

## Brief payload

```json
{
  "id": "brf_work_<N>_<short-slug>",
  "project": null,
  "topology": { "name": "agentry-self-host-v0", "version": 1 },
  "payload": {
    "issue_number": <N>,
    "issue_title": "...",
    "issue_body": "CREATE the Baz value type (per foo.md ## Baz)\nUPDATE the foo crate's public surface to export Baz (per foo.md ## Baz)",
    "acceptance": "cargo run -p quality-fast --bin quality-mech --release --quiet && bash scripts/arch-check.sh",
    "target_repo": "yg/agentry",
    "base_branch": "develop",
    "pr_title": "feat(<context>): <summary> (closes #<N>)",
    "pr_body": "<verb-structured description + AC + rationale>"
  },
  "budget": {
    "max_wall_seconds": 900
  },
  "escalation": "autonomous",
  "parent_brief": null,
  "submitted_by": "<session-id>",
  "submitted_at": "<iso-8601>"
}
```

`quality-mech` (introduced in PR #403) runs `cargo clippy -p <crate>
--all-targets -- -D warnings` and `cargo test -p <crate>` on the
closure of changed crates and their reverse-dep closure (computed via
cargo metadata). For big Rust projects this scopes the reviewer's
compile and test cost to changed work plus what depends on it; sccache
covers cold-start. Falls back to full workspace on root-level changes
(`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`) — the scoping fence
does not skip when the change could affect the whole workspace. For
briefs targeting tiny projects or where scoping has no benefit, the
workspace-wide pair `cargo clippy --workspace --all-targets -- -D
warnings && cargo test --workspace` remains valid.

`max_wall_seconds` covers the full role-by-role sequential run — coder
(claude prompt + cargo check) + reviewer (clippy + test) + shipper
(push + API call). 900s is a starting budget; tune per brief size.

## Dispatching

```bash
cat > /tmp/brief.json <<EOF
<payload above>
EOF

orchestrator submit /tmp/brief.json
```

Output: `{"submitted": true, "brief_id": "<id>", "stream_id": "..."}`.

## Observing

Trace stream (all events from all roles, ordered):

```bash
redis-cli -p 6380 -a "$(cat ~/.config/agentry/redis.password)" --no-auth-warning \
    XRANGE agentry:brief:<brief_id>:trace - +
```

Live via dashboard: `http://localhost:7800/brief/<brief_id>`.

Verdict:

```bash
redis-cli -p 6380 -a "$(cat ~/.config/agentry/redis.password)" --no-auth-warning \
    XRANGE agentry:verdicts - + | grep <brief_id>
```

Possible outcomes for a `VerdictKind`:

- `Shipped` — team's terminal role emitted shipped. On teams whose
  terminal is `ci-watcher-agentry`, this means the PR was also
  auto-merged on CI green; check the ci-watcher container's final
  event payload for `{merged:true, pr_url, pr_number}`.
- `Failed` — a role emitted failed and no rework budget remains (or
  the role has no upstream to rewind to). Read the trace stream +
  orchestratord log (`/tmp/agentry-orchestratord.log`) to diagnose.
- `ReworkNeeded` — intermediate state, not a terminal team outcome.
  Visible in the trace for reviewer-mechanical or reviewer-claude when
  a Blocker finding fires. The daemon rewinds to the coder with the
  finding payload in `TeamContext.messages`. If retry budget exhausts,
  the team resolves `Failed` with reason "rework requested but retry
  budget exhausted".
- `PermitViolation` — a role emitted a `tool_call` outside its
  `tool_allowlist` / `permit_scope`. Permit broker killed the
  container. Read `agentry:brief:<brief_id>:audit` for what was
  attempted.

## Responding to failures

- **Coder couldn't finish within `max_wall_seconds`.** Raise the budget
  and resubmit. If past ~1800s, break the task into smaller briefs.
- **Coder self-review emitted `failed` with unapplied-verb findings.**
  Read the findings in the verdict reason — claude-pre-commit caught
  that the diff was incomplete. File a finisher brief that targets ONLY
  the missed verbs.
- **Reviewer rejected (mechanical — fmt/clippy/test failure).** Read
  the last ~50 lines in the verdict reason. Either fix the issue_body's
  verb guidance or adjust the acceptance command.
- **Reviewer rejected (claude — design/clarity/invariant blocker).**
  Read per-finding `Model{reviewer_agent_id}` entries in the trace.
  Rework loop rewinds to coder for up to `team.max_retries=2` retries;
  exhaustion resolves Failed. If the blocker is out-of-scope (a
  pre-existing concern the scope-guardrail clause failed to bound),
  file that as a follow-up and re-dispatch the original intent in a
  more tightly-scoped brief.
- **Shipper failed to push.** Typically base moved. Resubmit; worktree
  allocates off current base_branch.
- **ci-watcher red.** Forge CI failed. Open the PR on the forge, read
  the failing check log, file a follow-up brief with the fix. The
  failed PR stays open until a superseding brief merges a fix (or the
  human closes it).
- **ci-watcher green → auto-merged.** Nothing to do. The next brief can
  dispatch immediately; the host bare clone auto-refreshes via the
  fetch refspec set by `ensure_bare_clone`.

## Cleaning up

A failed brief retains its workspace at
`~/.local/share/agentry/work/briefs/<brief_id>/` for audit (the root is
overridable via `AGENTRY_WORKSPACE_ROOT`, and is `$XDG_DATA_HOME/agentry/work`
when `XDG_DATA_HOME` is set). After diagnosing, remove it with:

```bash
rm -rf ~/.local/share/agentry/work/briefs/<brief_id>/
```

(A dedicated `orchestrator prune` command is planned; not yet built.)

Successful briefs destroy their workspace automatically on the team's
final `Shipped` verdict.

## Post-merge verify checklist

When a brief's PR merges on the forge, run this sequence BEFORE
dispatching the next brief. Skipping steps silently regresses the
pipeline (reseed-with-stale-binary is the classic pitfall).

```
# 1. Pull develop on the host clone.
cd /var/home/yg/workspaces/agentry && git pull --ff-only origin develop

# Transcripts dir must be writable by the host UID — rootless podman maps container-root to this UID via subuid; default install owner is root:root and breaks tee writes silently.
mkdir -p /var/lib/agentry/transcripts && [ "$(stat -c %u /var/lib/agentry/transcripts)" = "$(id -u)" ] || sudo chown $USER /var/lib/agentry/transcripts/

# 2. Rebuild orchestratord + orchestrator CLI.
cargo build --release --bin orchestrator --bin orchestratord

# 3. Restart the daemon with full env (redis auth, gitea token from
#    keepassxc, webhook secret). A token-missing daemon silently
#    rejects briefs with "GITEA_TOKEN not in daemon env".
pkill -f orchestratord
TOKEN=$(keepassxc-cli show -k ~/agent-zero/key/claude.key --no-password \
    -a Password ~/agent-zero/claude.kdbx gitea/agency.lab)
# (start script — see repo runbook; key env: AGENTRY_REDIS__URL,
#  AGENTRY_REDIS_PASSWORD, AGENTRY_WEBHOOK__SECRET, GITEA_TOKEN)

# 4. Reseed Redis so the new seed.rs content is live.
./target/release/orchestrator seed

# 5. Verify the new content is in Redis (not just compiled into the binary).
redis-cli -p 6380 -a "$(cat ~/.config/agentry/redis.password)" \
    --no-auth-warning GET agentry:role:reviewer-claude-agentry:v1 \
  | grep -oE "<expected clause snippet>"
```

The bare clone's `refs/heads/*` refresh automatically now (the fetch
refspec is set on clone by `ensure_bare_clone`). If you ever hit
"no changes produced" on a prose-only brief, diagnose the bare clone:
`git rev-parse refs/heads/develop` vs `cat FETCH_HEAD` — divergence
means the refspec is missing (shouldn't happen on clones created after
the `ensure_bare_clone` fix merged).

## Post-cutoff reality checks

Before submitting any brief:

- `scripts/arch-check.sh` passes on the current develop tip.
- `./target/release/provisioning up --spec provisioning/agentry.substrate.json` converges the substrate (network → redis trio → meili), idempotent and clean.
- `orchestrator seed` has been run against the current build (so the
  registry has the latest role definitions).
- `orchestratord` is running and has loaded the signing key.

After submitting: watch the trace stream until a verdict lands. Don't
walk away from a brief before it terminates — a stuck brief should
itself become a bug report (either raise the budget, or investigate
why a role didn't respect the wall-clock timeout).

## Observing a brief outcome

When a brief fails, do not re-dispatch before completing this probe
sequence. The canonical rule lives in CLAUDE.md ## Brief
failure-analysis discipline; this section is the operator-facing
reference for the same protocol.

**Step 1 — Read the state_log tail (last 6 entries):**

```bash
redis-cli -p 6380 -a "$(cat ~/.config/agentry/redis.password)" \
    --no-auth-warning \
    XREVRANGE agentry:brief:<brief_id>:state_log + - COUNT 6
```

**Step 2 — Read the trace tail for context:**

```bash
redis-cli -p 6380 -a "$(cat ~/.config/agentry/redis.password)" \
    --no-auth-warning \
    XREVRANGE agentry:brief:<brief_id>:trace + - COUNT 20
```

**Step 3 — Three-strikes rule.** If v1, v2, and v3 all failed on
the same blocker file:line:

- The verb-tweak path is closed.
- Do NOT dispatch v4 without a doctrine update.
- Escalate to the operator: provide the brief IDs, the shared
  blocker file:line, the `state_log` tail from each version, and
  your structural diagnosis.

A re-dispatch is only valid when the new verbs address a *different*
failure surface than the prior version, or the brief author can cite
the spec section that mandates the new approach. See CLAUDE.md ##
Brief failure-analysis discipline for the authoritative rule.

_poc_v6: 2026-04-25_
