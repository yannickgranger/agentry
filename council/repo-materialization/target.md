# Council target — repo-materialization canonical spec

**Scar:** the daemon's per-`target_repo` cfdb + specs cache that backs
contract anchor resolution at intake, `captain ground`, and
`captain freshness`. Recurring defect class (#620, #709, #616 + a manual
operator runbook) — a recurrence signal that the design, not the
individual fixes, is brittle.

**Full audit (read this first):**
`docs/audit/repo-materialization-architecture-audit.md` (this branch).

## §1 — Archaeology already on the table (verify, don't re-derive)

Current-code file:line (all on `develop`/this branch):

- `crates/orchestrator-runtime/src/daemon.rs:271-276` — `head_sha` is set
  to `payload.base_branch` (the string `"develop"`), a mutable branch name,
  not a resolved commit SHA. (F1)
- `crates/orchestrator-runtime/src/daemon.rs:260` — the whole extract path
  is gated behind `if brief.contract.is_some()`. (F5)
- `crates/orchestrator-runtime/src/intake_validation.rs:117-215`
  (`ensure_target_extracted`) — WRITER. Writes cfdb to
  `work_root/cfdb/<slug>/`, marker `…/<slug>.head_sha = req.head_sha`,
  specs to `work_root/specs/<slug>/`. Idempotency guard at :122-125
  (`existing == req.head_sha`). Clone at :137 is `git clone --depth 1`
  with no `--branch`/SHA checkout (F3). V1-limitation comment at :114-116.
- `crates/orchestrator-runtime/src/anchor_resolver.rs:35-45`
  (`ResolverContext::for_target_repo`) — READER. `cfdb_db` is the
  **hardcoded absolute** `/var/lib/agentry/cfdb/<slug>` (:37); `specs_dir`
  is `work_root/specs/<slug>` (:39). **Writer dir ≠ reader dir for cfdb**
  (F2). `from_env` (:260) has a THIRD default (`/tmp/agentry-cfdb-db-local`,
  keyspace `agentry`) (F4, F8).
- `crates/orchestrator-runtime/src/captain_freshness.rs:57`
  (`captain_ground_cache_dir`, keyspace `ground`) — a FOURTH cfdb cache.
- On-disk evidence: `~/.local/share/agentry/work/cfdb/yg_agentry/…head_sha
  = [develop]`; `/var/lib/agentry/cfdb/yg_agentry/…head_sha = [b4e8f2dc…]`.

8 findings F1–F8 are in the audit §3. Headline: **F2 — the intake cfdb
refresh writes a directory the resolver never reads; cfdb anchors only
resolve because `/var/lib/agentry/cfdb` is populated out-of-band by a
manual runbook.**

## §2 — What each lens must produce (3 sections, returned as your final message)

You are a council lens. Do your own archaeology (read the audit + the
cited code), then return — **as your final message to the council lead**,
NOT by writing shared files — exactly three sections:

- **§1 Archaeology (your lens).** What your lens sees, with file:line.
- **§2 Proposed spec contribution.** Concrete markdown fragments you think
  the canonical spec must contain: concept `##`/`###` headings (each MUST
  map to a real root `pub` type — see dialect constraint below),
  `- depends on:` / `- implements:` edges, prose Operational-invariants
  (each with an explicit **WHY:**), and — if the concept crosses bounded
  contexts — a Context Mapping pattern (ACL / shared_kernel /
  published_language / conformist). Also: your proposed cfdb ban-rule(s)
  (what literal/structure to ban, in which scope, why zero existing
  violations).
- **§3 Non-negotiables.** Rules you insist on; mark CONTESTED if you
  suspect another lens disagrees.

**Do NOT read other lenses' output during your run** (parallel isolation).

## §3 — The two questions the council must settle

1. **Bounded context: new `specs/concepts/repo_materialization.md`, or
   EXTEND `specs/concepts/anchor_resolver.md`?** Apply the bounded-context
   test ("which context OWNS the concept") and the spec-first split-brain
   test. anchor_resolver owns *resolution*; the cache/materialization may
   be a distinct concept (the thing resolution reads from) or the same
   context. Decide and justify.
2. **Canonical identity + invariants.** The audit's target: cache identity
   = resolved commit SHA; one config-driven root (precedence: config value
   → relative-to-known-base → never an absolute compile-time literal); one
   writer / one reader / one key; cfdb + specs both derived from a single
   SHA-pinned materialization; `(repo, sha)`-portable for the Executor port
   R3 (RFC #722 / #727). Confirm, refine, or contest these.

## §4 — Hard dialect constraint (agentry graph-specs, `specs/dialect.md`)

agentry's gate is **strict concept-level equivalence, zero tolerance, NO
baseline, and NO `status: draft` front-matter suppression** (unlike the
qbot RFC-034 template). Therefore:

- Every `##`/`###` heading in the spec MUST correspond to a real top-level
  `pub struct/enum/trait/type` in `crates/`. A heading for a not-yet-built
  type **breaks `graph-specs check`**.
- The materialization restructure types (S2–S5) do not exist yet → they go
  in **prose + Operational-invariants** (graph-specs ignores prose,
  paragraphs, and non-prefixed bullets), NOT as headings, until their
  implementation PR creates the type.
- `##` headings authored now may only be types that exist today (and are
  not already covered by another spec — that would be a spec-side
  split-brain). The spec must pass `graph-specs check --specs specs/concepts/
  --code crates/` at commit.

Dialect reference: `specs/dialect.md`. Template references (existing
agentry concept specs): `specs/concepts/anchor_resolver.md`,
`specs/concepts/captain_freshness.md`, `specs/concepts/permits.md`,
`specs/concepts/runner.md`.

## §5 — cfdb ban-rule deliverable

The council also designs the anti-drift cfdb ban-rule(s)
(`.cfdb/queries/*.cypher`), mirroring the Executor arc R5 pattern and the
existing rules (e.g. `.cfdb/queries/arch-ban-inline-container-name.cypher`,
`arch-ban-target-repo-slug-free-fn.cypher`). Constraints (project rule):
each new `.cypher` ships with a justification header citing the spec
source, and **zero existing violations** (fix any in the same PR). cfdb
v0.4.0+ extracts string `:Literal` nodes (RFC-041). Candidate bans: a
hardcoded cfdb cache-path literal (e.g. `/var/lib/agentry/cfdb`), a second
divergent cfdb root, branch-name-as-cache-key. Propose the matchable
structure.

## §6 — Verdict-shape escalation signal

If the council surfaces ≥3 CONTESTED non-negotiables, the lead escalates
to a second round. Otherwise the lead synthesizes:
`specs/concepts/repo_materialization.md` (or the anchor_resolver extension)
+ the cfdb rule + `council/repo-materialization/synthesis.md`, then runs
`graph-specs check` + `cfdb violations` to validate before commit.
