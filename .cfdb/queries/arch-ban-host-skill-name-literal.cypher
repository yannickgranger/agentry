// arch-ban-host-skill-name-literal.cypher — ban host-side agent-tool
// *skill* names (Claude-Code slash-commands) from appearing as string
// literals in agentry production source, so nothing that becomes part of
// agentry depends on a host-brand skill that does not cross the agent-
// container boundary.
//
// Spec source: `specs/concepts/brief_contract.md` §
// `#### Grounded-fact accountability` (brand-agnostic property) and the
// accountability-spine RFC
// `docs/rfc/RFC-positionless-briefs-and-relational-resolution.md` § §16 R7
// (the operator-flagged portability rule, 2026-06-06).
//
// Rationale (brand-agnostic portability): agentry is **agnostic about the
// brand of the agents it dispatches** — claude today, grok / gemini /
// others tomorrow. Claude-Code *skills* (`/discover`, `/prescribe`,
// `/gate-intent`, `/fix-mechanical`, `/work-issue`, `/quality-all`,
// `/audit-all`, …) are HOST-side Captain tooling: slash-commands resolved
// by the operator's Claude-Code harness, NOT by anything inside an agent
// container. A skill name baked into agentry production source — most
// dangerously into an agent-facing prompt (`agentry-role-runtime`'s
// `build_coder_prompt` / `build_recon_prompt`) — instructs the agent to
// invoke a command that does not exist in its container, and silently
// couples agentry to one agent brand. The brand-agnostic substitute is
// always the *content* of the skill (the deterministic queries, the gate,
// the artifact), never its host name: a grounded-fact triple
// (`brief_contract.md ## Assertion`) re-executed by the daemon is the
// portable form; `/discover` is not. The accountability mechanism the RFC
// ratifies is itself content-based precisely so it survives a non-Claude
// Captain — this fence keeps the surrounding production text honest to that.
//
// Mechanism: cfdb v0.4.0+ models `:Literal` nodes for `syn::Lit::Str`
// occurrences in source (RFC-041). This rule matches any production
// (`is_test = false`) literal whose value contains a leading-`/`
// host-pipeline skill name, followed by a word boundary
// (`[^a-z-]` or end-of-string) so a longer identifier that merely starts
// with a skill name (`/gate-intentional`) does not false-match. `(?s)`
// dotall is required because agentry prompts are large multi-line
// `format!` literals — the skill token may sit on any line of the string.
//
// Why the leading `/` is the load-bearing discriminator: a host *skill*
// is invoked as a slash-command (`/discover`); a *tool binary* is invoked
// bare (`cfdb`, `ra-query`, `graph-specs`, `rg`) and a *filesystem path*
// has further structure (`/workspace`, `/recon/decision.json`,
// `/usr/local/bin/ship`). Requiring `/<skill-name>` from the enumerated
// host-pipeline set bans the skill form while leaving tool binaries and
// real paths untouched — verified: the agent prompts carry `/workspace`,
// `/recon/decision.json`, `/usr/local/bin/ship` and none match.
//
// Enumerated set: the host *pipeline* skill family (the discover →
// prescribe → gate → quality → audit → verify chain) — the skills most
// likely to be copied out of the operator's global doctrine into agentry
// text. Extend the set if a new host skill risks leaking; the list is a
// closed enumeration, not a baseline (it bans names, it does not tolerate
// existing ones).
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   None. Verified zero violations repo-wide on the accountability-spine
//   branch: a `MATCH (l:Literal) WHERE l.is_test = false AND l.value =~
//   <this pattern>` returns EmptyResult. The agent-facing prompts in
//   `crates/agentry-role-runtime/src/prompt.rs` are already skill-free
//   (they name `rg`/`grep`/`Read`/`ra-query`/`graph-specs` — tools, not
//   slash-commands).
//
// Companion-trigger surface: a violation of this rule is itself the
// negative test — adding `/discover` (or any enumerated skill name) to any
// production literal, e.g. a future prompt edit copied from host doctrine,
// would emit a `:Literal` row matching the pattern + `is_test = false`.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-host-skill-name-literal.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.is_test = false
  AND l.value =~ '(?s).*/(discover|prescribe|fix-mechanical|work-issue|sweep-epic|to-issues|prepare-issue|boy-scout|verify-issue|gate-intent|gate-contract|gate-domain|gate-reality|quality-all|quality-hygiene|quality-metrics|quality-architecture|quality-lint|quality-tests|audit-all|audit-split-brain|audit-duplication)([^a-z-].*|$)'
RETURN l.file, l.line, l.col, l.value
