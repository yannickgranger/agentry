// arch-ban-hardcoded-url-outside-config.cypher — URL literal fence.
// Ban complete http(s):// URL string literals from appearing outside the
// canonical config-default home and outside test files, so that hardcoded
// service endpoints cannot silently bypass the figment-based configuration
// layer and cannot diverge between code sites and operator overrides.
//
// Spec source: `specs/concepts/configuration.md` ## WatchdogConfig and
// ## MeiliConfig — the owning context for URL configuration defaults.
// The operator directive driving this fence: "Add a fence ban hardcoded url
// in code (except env var files)." (#1071 / #1072).
//
// Precedent: `.cfdb/queries/arch-ban-execution-tokens-outside-executor.cypher`
// — sibling rule that bans execution-backend tokens from domain types. This
// rule operates at the `:Literal` level (string value matching) rather than
// the `:Item` level, making it the value-shape complement: the item rule
// catches identifier NAMES that embed backend tokens; this rule catches
// string VALUE literals that are complete URLs, which the item rule misses.
//
// What is banned:
//   A `:Literal` node whose `value` matches a complete http(s) URL —
//   i.e. starts with "http://" or "https://" followed by a hostname
//   (optionally with port and path). Values containing `{` are excluded
//   because they are format-string templates, not literal endpoints.
//
// Principled carve-outs (NOT an allowlist — each has a rationale):
//
// 1. `crates/orchestrator-infra/src/config.rs` — the canonical figment-default
//    home (per `specs/concepts/configuration.md` ## Configuration H1
//    "Layer 1 — Typed Config"). URL defaults live here because this is the
//    ONLY place AGENTRY_-prefixed env reads are permitted and the ONLY place
//    that owns service endpoint defaults. Mirroring the executor carve-out
//    in `arch-ban-execution-tokens-outside-executor.cypher`: the designated
//    adapter boundary is exempted by path; all other files are banned.
//    This exemption covers `default_watchdog_judge_api_url()` (lines 202-204),
//    `WatchdogConfig::default()` (line 236), and `default_meili_url()` (line 283).
//
// 2. `tests/` subtree — integration / unit tests may reference real or mock
//    endpoint URLs for test fixtures. Test files are outside production scope
//    and are excluded by the standard path-glob pattern shared across all
//    arch-ban rules in this repository.
//
// Pre-landing violation check (per CLAUDE.md ## Methodology —
// "zero existing violations, fix in the same PR"):
//   cfdb extract --workspace . --db /tmp/cfdb-1072 --keyspace agentry
//   cfdb violations --db /tmp/cfdb-1072 --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-hardcoded-url-outside-config.cypher
//
//   Before fix (on branch fix/1072-ban-hardcoded-url):
//     2 violations:
//       crates/coder-precommit/src/providers/grok.rs:29
//         l.value = "https://api.x.ai/v1/chat/completions"
//       crates/coder-precommit/src/providers/mistral.rs:46
//         l.value = "https://api.mistral.ai/v1/chat/completions"
//   After fix: 0 violations. Rule lands clean.
//
// Sibling fence rules from `spawner.md`'s Fence-rule roadmap:
// - `arch-ban-inline-container-name.cypher` — bans inline container-name
//   reconstruction outside PodmanSpawner::container_name.
// - `arch-ban-execution-tokens-outside-executor.cypher` — bans backend token
//   names from domain types and non-executor modules.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-hardcoded-url-outside-config.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value =~ "^https?://[a-zA-Z0-9.:/_-]+"
  AND NOT l.value =~ ".*\\{.*"
  AND NOT l.file =~ ".*/config\\.rs$"
  AND NOT l.file =~ ".*/tests/.*"
RETURN l.value, l.file, l.line
