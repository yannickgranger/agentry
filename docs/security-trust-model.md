# Security & Trust Model

Security doctrine extracted from `specs/concepts/secrets.md` during the
2026-05-23 concept-extraction drain (PR #861 worklist, PR #864
methodology). Cross-cutting policy that serves every context handling
secrets, tokens, or sensitive payloads.

## Forbidden patterns

- Never bind-mount a host user-config file (e.g. `~/.claude/settings.json`)
  into a container. Container-bound config must be repo-owned under
  `containers/**/` and materialized at seed time (see PR #21 for the
  incident that established this rule).
- Never log the plaintext of any secret in this ledger. Tracing emits
  role name, brief id, and tool name — never the `passthru_env` values,
  never the contents of `signing.key`, never the webhook header.
- Never commit a secret into the repo, even a test-fixture one. Tests
  that need a signing key generate a fresh ephemeral one in a
  `tempfile::tempdir()` and discard it.
- Never widen `signing.key` mode past 0600 as a debugging shortcut —
  the load-time mode check exists to make that mistake loud.
