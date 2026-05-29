# specs/drafts

Validated-but-deferred concept specs. Council-ratified, `status: draft`,
`code_landing_pr: null` — doctrine the fleet has agreed on but has NOT
scheduled for implementation.

These live deliberately OUTSIDE `specs/concepts/` so the graph-specs CI
gate does not parse them (see `specs/dialect.md ## Registry boundary`).
The directory is itself the signal: a spec here is settled but dormant.

**Do not implement a spec while it lives here.** Implementing it adds
`pub` items with no `specs/concepts/` heading, which the gate rejects as
code→spec orphans. To begin implementation, `git mv` the spec into
`specs/concepts/` in the same PR that lands the code, flip `status:`, and
set `code_landing_pr`.
