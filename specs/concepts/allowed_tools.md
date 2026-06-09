# Allowed tools

> Status: **ratified**. Code landing PR: #233b-1. The type is wired into
> `AgentRole.allowed_tools` and propagated through `mint_permit` into
> `WorkPermit.allowed_tools`. The `stream_claude` consumer (typed
> `emit_tool_refused` + `parse_tool_refusal`, lifting `parse_allowed_tools`)
> landed in #247; the refusal-observation concept is folded into
> `agent_contract.md ## EventKind` (`#### Refusal observation`).

The bounded context that owns *pre-spawn tool fencing for Claude-CLI roles*.
A role spawns the `claude` binary with `--allowedTools <pattern>...`; the
patterns name Claude tools (`Bash(cargo fmt:*)`, `Read`, `Edit(*.rs)`) and
follow Claude's own pattern grammar. The fence runs inside the Claude
process before any tool can fire — violations never reach the daemon.

This is intentionally distinct from the daemon-side `ToolAllowlist` in the
`permits` context: that one carries exact-match symbolic names (`bash`,
`read`, `edit`) and is enforced post-hoc by the permit broker against
`tool_call` events. The two grammars live in two different value domains
and are NOT auto-synchronised — they enforce at different layers, against
different vocabularies, with different failure shapes (Claude refusal vs.
daemon kill).

## AllowedTools

The list of `claude --allowedTools` pattern strings a role declares for its
spawned Claude process. Open-ended grammar — patterns are passed through to
the Claude CLI verbatim. Carried as a `Vec<String>` newtype with serde
round-trip; consumers are the role spec field (#233), the refusal observer
(#247), and the `stream_claude` arg-builder.

The `stream_claude` arg-builder consumer was wired in #1195:
`agentry_role_runtime::claude::build_claude_command` accepts
`allowed_tools: &[String]` and emits `--allowedTools <pattern>...` as
trailing argv entries before the optional positional prompt. Roles that
thread the permit's `allowed_tools` (coder-claude, reviewer-claude) get the
per-role fence; roles that pass `&[]` (planner, archaeologist) defer to the
container-mounted `~/.claude/settings.json::permissions.allow` until their
own permits land. Without this wiring the per-role allowlist was decorative
— a regression that allowed the coder to invoke `cargo build --workspace`
under the container's `Bash(*)` permission despite the role declaring a
restricted compile-tool allowlist rather than the container-wide
`Bash(*)`. (The coder now declares no compile pattern at all — see
`INV-allowed_tools-coder-no-compile-path`.)

## Check

One entry in `quality-fast`'s JSON report. Carries the check `name`
(e.g. `cargo-check[quality-fast]`), an `ok` boolean, and the captured
`stdout` / `stderr` from the underlying CLI. The constructor
`Check::skipped(name, reason)` builds an `ok = true` record with
`stderr` set to the reason, used when a tool is not on PATH or the
input scope is empty (`changed_crates` empty → the
`Check::skipped("cargo-check", "no changed Rust crates")` placeholder
keeps the report shape informative).

`quality-fast` is a scoped compile-feedback tool run by the verifier
tier (`reviewer-mechanical-agentry`), NOT by the coder: the coder
container ships no Rust toolchain and has no compile path at all (see
`INV-allowed_tools-coder-no-compile-path` below and CLAUDE.md
`## Coders read code; they do not compile`). After Brief 237a, its check
inventory is: `cargo-fmt[<crate>]` (`cargo fmt --check -p <crate>` per
changed crate), `cargo-check[<crate>]` (`cargo check -p <crate>
--all-targets` per changed crate), `cargo-clippy[<crate>]` (`cargo
clippy -p <crate> --all-targets -- -D warnings` per changed crate),
`cfdb[<query>]` (pre-paid scoped Cypher queries against the cfdb
index, scoped via `--files` to the changed file set),
`ra-query-pub-surface[<crate>]` (pub-surface query per changed crate),
and `arch-check` (`bash scripts/arch-check.sh`, whole-repo invariant).

Scope is **changed crates only** (`git diff --name-only HEAD` →
`derive_changed_crates`). There is no `--workspace` escape hatch:
workspace-wide `cargo check` / `cargo clippy` / `cargo test` runs only
at the substrate validators downstream (see `validation.md`). Design
intent is that the verifier tier uses `quality-fast` for scoped compile
feedback, with the heavier whole-workspace pass deferred to the slow
tier so the signal stays scoped to what the brief actually touched. The
coder never invokes it — it reads the source instead.

A second binary in the same crate, **`quality-mech`**, is the
reviewer-grade scoped acceptance tool — intended for use as a brief's
`payload.acceptance` command on Rust workspaces too large to fit
`cargo {clippy,test} --workspace` inside the brief budget. Scope:
`cargo clippy -p <crate> --all-targets -- -D warnings` for every
changed crate, plus `cargo test -p <crate>` for the reverse-dependency
closure of those crates (computed via `compute_rev_deps_closure`,
which walks `cargo metadata` to invert the workspace dep graph). When
a workspace-root file changes (root `Cargo.toml`, `Cargo.lock`,
`rust-toolchain.toml`), the changed-crates set is overridden to all
workspace members — root edits affect every crate, so scoping would
miss regressions (`workspace_root_touched: true` in the report).
`quality-mech` does NOT invoke cfdb / ra-query / arch-check —
inner-loop coder-triage tools stay in `quality-fast`; arch-check is
invoked separately at brief acceptance. Diff base defaults to
`origin/develop...HEAD` and falls back to `HEAD~1..HEAD`; override
with `--base <branch>`. Adopt opt-in by setting `payload.acceptance`
to a `quality-mech`-based command on a per-brief basis; the
reviewer-mechanical runner's `DEFAULT_ACCEPTANCE` remains
`cargo test --workspace`.

#### Operational invariants

- INV-allowed_tools-claude-pattern-grammar: **`AgentRole.allowed_tools` values are claude pattern strings (`Bash(cargo fmt:*)`, `Read`, `Edit(*.rs)`) following Claude's own pattern grammar.** Per H1: the fence runs inside the Claude process before any tool can fire; violations never reach the daemon. The grammar is Claude-defined, not agentry-defined.
  [enforced-by: prose-only — values are passed verbatim to `claude --allowedTools <pattern>...` at spawn time; behavioural coverage in spawner integration tests; retire-when: never — the wire shape is Claude's grammar, not agentry's]

- INV-allowed_tools-distinct-from-tool-allowlist: **`allowed_tools` patterns are intentionally distinct from `permits::ToolAllowlist` and are NOT auto-synchronised.** Per H1: `allowed_tools` carries claude pattern strings enforced inside Claude pre-emit; `ToolAllowlist` carries exact-match symbolic names enforced post-hoc by the permit broker. Two grammars, two layers, two failure shapes (Claude refusal vs. daemon kill).
  [enforced-by: prose-only — boundary noted in H1; behavioural coverage in tool-refused emission tests on both code paths; retire-when: never — distinct-grammar is doctrine, not transitional]

- INV-allowed_tools-coder-settings-no-bash-wildcard: **The settings.json mounted into the coder containers (`coder-claude-agentry`, `coder-doc-claude-agentry`) MUST NOT carry a `Bash(*)` wildcard in `permissions.allow`.** Claude unions `~/.claude/settings.json::permissions.allow` with the per-role `--allowedTools`; a `Bash(*)` wildcard in the mounted settings therefore DEFEATS the per-role fence — the coder's specific `allowed_tools` list becomes decorative and the coder can run `cargo build`, `rustc`, or escape via `sh -c '...'`. That is the "coders compile-to-guess instead of reading code" failure: it burns container budget, fills disk, and runs 2-3× longer. The coder roles mount a dedicated `claude-container-settings-coder.json` whose `permissions.allow` carries NO `Bash(*)` (so the coder's Bash surface is *exactly* its explicit `allowed_tools`, which excludes cargo/rustc/sh) plus a defense-in-depth `permissions.deny` of `Bash(cargo:*)` / `Bash(rustc:*)`. The coder has no sanctioned compile path at all: its image (`debian:trixie-slim`) ships no Rust toolchain, its `tool_packs` is empty, and `.agentry/profile.toml` keeps `[coder].tool_packs` empty so spawn-time augmentation cannot re-attach one — compilation belongs solely to the verifier tier (`reviewer-mechanical-agentry`). Non-coder claude roles keep the broad shared settings; only the compile-to-guess offenders are locked down.
  [enforced-by: `coder_settings_no_bash_wildcard` test in `crates/orchestrator-runtime/tests/`; retire-when: never — whitelist-not-blacklist is the only robust defense against shell escape]

- INV-allowed_tools-coder-allowlist-rtk-aligned: **The coder containers (`coder-claude-agentry`, `coder-doc-claude-agentry`) KEEP the RTK `PreToolUse` Bash hook, and the coder `allowed_tools` MUST carry the `rtk`-rewritten forms the hook emits.** RTK (the "Rust Token Killer") is a token-optimizing CLI proxy; its value is highest on the coder — the fleet's heaviest, most recon-intensive role — so the hook is retained, not stripped. The hook rewrites each discovery command to its `rtk <cmd>` form before the permission check sees it (`grep`/`rg` → `rtk grep`, `git {status,diff,show}` → `rtk git …`, `cat`/`head`/`tail` → `rtk read`, `find`/`ls` → `rtk find`/`rtk ls`). The coder's restrictive `allowed_tools` therefore lists those rewritten forms (`Bash(rtk grep:*)`, `Bash(rtk git diff:*)`, `Bash(rtk git show:*)`, `Bash(rtk read:*)`, `Bash(rtk find:*)`, `Bash(rtk ls:*)`); without them the rewritten command matches no allowlist entry and is rejected `requires approval`, and — with no approver in the autonomous container — every discovery command hard-errors, blinding recon (#1588 — 38 such blocks in one session on `brf_work_1587`). The allowlist lists *specific* `rtk <cmd>` forms, never a `Bash(rtk:*)` wildcard, so `rtk cargo` / `rtk rustc` match nothing and the `INV-allowed_tools-coder-no-compile-path` deny stands. The corrective for #1588 is align-the-allowlist, not remove-RTK: stripping RTK from the coder would forfeit the token optimization exactly where it matters most and worsen the context-exhaustion (`unexpected_exit`) failure mode. Both settings files are materialized from their checked-in repo sources by `seed::materialize_container_claude_settings` (general → `claude-container-settings.json`, coder → `claude-container-settings-coder.json`) so the host files cannot drift from source.
  [enforced-by: `coder_settings_keep_rtk_hook_and_allowlist_is_rtk_aligned` test in `crates/orchestrator-runtime/tests/`; retire-when: never — an RTK-aligned allowlist is how the coder keeps token optimization without blinding recon]

- INV-allowed_tools-coder-no-compile-path: **The coder roles (`coder-claude-agentry`, `coder-doc-claude-agentry`) have NO in-container compile path.** The coder image is `debian:trixie-slim` (a glibc-2.41+ trixie base compatible with the mounted host-built runner, but with no Rust toolchain — distinct from `reviewer-mechanical-agentry`'s `rust:1.96`), the role `tool_packs` is empty, no `Bash(quality-fast:*)` / `cargo` / `rustc` pattern appears in `allowed_tools`, and `.agentry/profile.toml` keeps `[coder].tool_packs` empty so the spawn-time `augment_role_with_profile` append cannot re-attach a compile pack the seed role dropped (the second injection point). The coder reads code (`rg`, file reads, `ra-query` / cfdb, `specs/concepts/`); it does not compile. Compilation belongs solely to the verifier tier (`reviewer-mechanical-agentry`), which runs `quality-fast` / `quality-mech` against the proposed diff in its own ephemeral container. Compile-to-guess burns container budget, fills disk, and runs 2-3× longer than reading the source (the #1270 1.9T target-tree leak).
  [enforced-by: `seeded_coder_role_carries_no_compile_pack`, `coder_allowed_tools_excludes_cargo_and_wildcard`, `agentry_self_profile_coder_carries_no_compile_pack` tests in `crates/orchestrator-runtime/tests/`; retire-when: never — the coder/verifier compile split is doctrine (CLAUDE.md ## Coders read code; they do not compile)]
