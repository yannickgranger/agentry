# Formatter

The bounded context that owns the *deterministic post-coder auto-fix
step* of the `agentry-self-host-v0` pipeline. A toolchain container
(`formatter-agentry`) sits as the single sequential node between the coder
and the verifier fan-out: after the coder publishes its edits to
`origin/auto/<brief_id>` (`agent_contract.md ## CoderSelfRetry` exitpoint via
`git_diff::commit_and_push_v1`), the formatter runs `cargo clippy --fix` (for
machine-applicable lints) then `cargo fmt` over that branch and re-publishes
the result, so `cargo fmt --check` and the clippy gate pass by construction and
neither formatting nor a machine-fixable clippy lint is ever a coder rework
reason.

The coder ships no Rust toolchain by design (`runner.md` — the coder role's
`binaries` omit cargo; #1494, #1576). Both formatting and machine-applicable
clippy lints are deterministic — there is exactly one correct answer — so they
are **auto-fixed here, never gated**: gating-and-reworking an actor that cannot
run the toolchain is a guaranteed rework loop against an unsatisfiable check
(the fmt failure #1581 on PR #1580, where a toolchain-free coder could not add
a trailing comma `cargo fmt --check` demanded; and the #948 scar, where two
consecutive attempts each `budget_exhausted` on a different trivial
machine-fixable clippy lint — `redundant_closure`, then
`manual_pattern_char_comparison` — that the coder could not have caught). Only
NON-machine-applicable lints (genuine design issues) remain for
`reviewer-mechanical` to gate as legitimate rework.

The runtime lives in `agentry_role_runtime::formatter` (the pure-logic
[`FormatOutcome`] vocabulary) and the `formatter-runner` binary (the role
lifecycle: read bundle, `cargo fmt`, `commit_and_push_v1`, emit done). The
role catalog entry is owned by `registry.md` (`formatter-agentry-v1`); this
spec owns only the auto-format step's outcome model and its degrade-open
contract.

**Distinct from `validation.md`.** Validation owns deterministic *gates* run
against a candidate diff that produce a verdict (`ValidatorPipeline`, run by
the ship tool). The formatter **mutates** the candidate — it commits a
reformat — and never produces a verdict. Mutate-before-the-gates is a
different bounded context from gate-the-candidate.

**Distinct from `review.md`.** The formatter emits no `ReviewFinding`; it is
not a quality gate and never routes rework. Its only outward signal is the
[`FormatOutcome`] on the trace stream. clippy — which *is* judgment-bearing
(real lints require code changes) — stays a gate in `reviewer-mechanical`
(`validation.md`); the formatter's sole contribution is the fmt auto-fix.

## FormatOutcome

The fmt-level result of the formatter's `cargo fmt` pass over the coder's
branch. Two variants, both terminal-success (the formatter degrades open, so
neither is a verdict):

- `Reformatted` — `cargo fmt` changed files; the reformat was committed and
  pushed to `origin/auto/<brief_id>` on top of the coder's commit
  (`git_diff::CommitAndPushOutcome::Pushed`).
- `AlreadyClean` — the tree was already formatted; `git add -A` staged
  nothing (`CommitAndPushOutcome::NothingToCommit`).

`from_commit` maps the git-level `CommitAndPushOutcome` (was a commit pushed)
to this fmt-level meaning (did formatting change anything); `label` is the
stable lower-snake string emitted on the trace stream's `format` field.
Distinct from `CommitAndPushOutcome` (`agent_contract.md`-adjacent git
plumbing): that records the publish mechanics, this records the formatting
meaning the role reports.

#### Operational invariants

- INV-formatter-auto-fix-not-gate: **The formatter mutates and re-publishes;
  it never emits a `rework_needed`/`failed` verdict for a formatting
  difference.** fmt is deterministic, so a formatting difference is corrected
  in place, not reworked back onto an actor (the coder) that has no toolchain
  to satisfy the check.
  [enforced-by: prose-only — `formatter_runner.rs` calls `emit_done(Shipped, _)`
  on every path; behavioural coverage asserts `FormatOutcome::from_commit`
  maps both `CommitAndPushOutcome` variants to a success outcome; retire-when:
  never — auto-fix-not-gate is the doctrine boundary that closes the fmt
  rework loop (#1581).]

- INV-formatter-degrade-open: **Every error path (cargo-fmt failure, missing
  brief id, commit/push failure) emits `done shipped`, never `done failed`.**
  A formatter hiccup must never strand a brief; `reviewer-mechanical`'s
  `cargo build` catches non-parsing code and CI's `cargo fmt --check` is the
  ultimate backstop. Mirrors `ac_verifier.md ## Degrade-open contract`.
  [enforced-by: prose-only — each `Err`/empty arm in `formatter_runner.rs`
  short-circuits to `emit_done(Shipped, _)`; retire-when: never — inverting
  the blast radius (a formatter outage failing briefs) is the anti-goal.]
