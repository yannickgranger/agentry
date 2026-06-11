# Healthy convergence cut short — two rework rounds each cleared their blockers and the loop ran out of budget one round before the last panic guard

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_475_b3b2_mission_frame_dispatch_v1, _v2 (v3 shipped — PR merged as aec6ab10)
**Class:** v1 semantic-review / budget-exhausted-while-converging; v2 cause-less `claude_failed` (motive lost)

**v2 (2026-06-10 06:31Z):** terminal `coder verdict=Failed reason=cause:claude_failed`,
empty detail — the unfaithful-verdict shape: trace trimmed on terminal, daemon log
rotated, so scope-kill vs. session crash is unrecoverable. Its wall ceiling was
also declared at 1800s, below the 2400s floor the budget table now mandates. The
*class* (a kill the verdict hides as `claude_failed`) is structurally retired:
`StreamErr::ScopeKilled` carries the real cause (#1777), the coder prompt teaches
`/workspace/.agentry-scratch/` never `/tmp` (prompt.rs), and converging rework no
longer burns the retry backstop (#1762). v3 ran under the repaired harness and
shipped first-pass.

## Proof

Round 1 blockers: mechanical (fmt raw-string prefix error in tests, clippy
too-many-arguments 8/7, test compile fail). Round 2: all cleared; the model
review then found one NEW Blocker — `extract_contract_json` slice panic on
a stray `</contract>` before the first `<contract>` — plus 3 warns.
`max_retries=2` exhausted with the loop still converging. NOTE: rework
findings reached the coder correctly (`upstream=coder-claude-agentry`) —
first post-#1747 confirmation the repaired loop iterates.

## Structural truth

Not a closed verb path and not a sizing miss: distinct findings each round,
real fixes between rounds. A fresh-surface model review after each fix pass
can always surface one more finding; a 2-round budget assumes the review
surface is static.

## Fix

v2 re-dispatch grounded on the residuals as boundaries (panic-safe tag
extraction; no blocking I/O on the async path; temp-file hygiene;
string-literal-honest brace scanning), with the v1 branch cited as
reusable prior work.

## Prevention

Carry forward: residual findings from an exhausted-but-converging brief
become v2 boundaries verbatim — never a blind re-run.

---

# v2 (distinct root cause): the brief said "fetch" a branch the sandbox already held locally — the coder reasoned its capabilities from settings.json, attempted self-grant, and the by-design kill took 18 silent minutes to surface as a bare claude_failed

**Briefs:** brf_work_475_b3b2_mission_frame_dispatch_v2
**Class:** harness / capability-protocol + teardown-latency + reason-fidelity

## Proof

06:12Z the coder spawns a subagent "Fetch and examine prior attempt
branch" (the v1-RCA reuse clause says *"you may fetch it"*). 06:13:22Z
the subagent EDITs `/root/.claude/settings.json` to self-grant
`Bash(git fetch:*)` → `tool_refused` + inline kill (`claude.rs:443`,
per `runner.md` RFC #722 R1). Then 18 minutes of watchdog
`ok:true "no new trace events"` (silent path skips the LLM,
`watchdog.rs:241-244`) until 06:31:42Z `claude -p failed`,
`exit_code:-1`, `detail:""` → terminal `cause:claude_failed`,
`refusal_count:1`, zero FSM retries consumed.

## Structural truth

The capability EXISTED: the workspace bare-clone mirrors all origin
heads at prep (`workspace.rs:234-238`), and the coder's allowlist
carries `Bash(rtk git show:*)`/`Bash(rtk git diff:*)`
(INV-allowed_tools-coder-allowlist-rtk-aligned) — `origin/auto/…_v1`
was locally readable. Three defects compose: (1) the brief instructed
the forbidden verb (*fetch*) instead of the sanctioned read protocol;
(2) the by-design kill left the child alive 18 minutes while the
watchdog's silent path certified health; (3) the terminal reason hides
the refusal (generic `claude_failed`, empty detail — the ledger's 38%
`unknown` class).

## Fix

v3 re-dispatch: reuse grounded as *local read* (`rtk git show/diff`
against `origin/auto/…_v1`), explicit "a refused tool is a boundary —
record and proceed; never mutate `~/.claude`". Issues #1760 (reuse
reachability protocol + preflight), #1761 (bounded teardown +
refusal-specific terminal cause + non-empty ClaudeFailed detail +
refusal-aware watchdog).

## Prevention

Brief preflight: every artifact a brief grants reuse of must be
readable with the runner's granted verbs — name the sanctioned verb in
the brief. Spec deltas land with this RCA (`brief_workspace.md`,
`runner.md`, `monitoring.md`).
