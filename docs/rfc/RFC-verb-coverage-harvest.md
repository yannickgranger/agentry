# RFC: Verb-coverage harvest — drain behavioral drift from the verb-heavy crates, with a self-enforcing A→B path

Status: DRAFT (for council)
Author: captain (Claude), 2026-05-22
Decision driver: operator — "the most drifted crates (orchestrator-runtime, the orchestratord daemon) are simultaneously the most under-specced; graph-specs / cfdb do not track enough. Find a self-enforcing path / dogfood to resorb the debt — and track A→B to go the full path, not stopping at half A."

## 0. The finding — drift is not "stale specs", it is a tool blind spot

`graph-specs check` reports `0 violations` on develop tip. That number is an
artifact of *what graph-specs measures*, not of architectural health.

graph-specs enforces exactly **one** of its four designed equivalence levels:
**concept ⟺ `pub type` name**, bidirectionally. Evidence from the corpus: across
all 35 specs there are **0 `rust` fenced blocks, 0 `implements:`, 0 `returns:`,
15 `depends on:`** bullets — signature-level and relationship-level equivalence
are never exercised. The Rust reader, by design, **"ignores impl/fn/const/static."**

So graph-specs is a **noun vaccine**. It inoculates the type *vocabulary*. It is
structurally blind to **verbs** — functions, FSM transitions, run-loops, data-flow.
And the drift ranking is exactly the verb-to-noun ratio:

| crate | pub fn | pub type | LOC | fraction graph-specs sees |
|---|---|---|---|---|
| **orchestrator-runtime** | 144 | 49 | 16,331 | 49 / 193 |
| **agentry-role-runtime** | 123 | 28 | 10,476 | 28 / 151 |
| orchestrator-types | 43 | 86 | 3,353 | mostly tracked (a type crate) |
| orchestrator-infra | 31 | 19 | 1,246 | ~half |
| coder-precommit | 18 | 13 | 1,285 | ~half |

`orchestratord`'s run loop is `daemon.rs`: **2,643 LOC, 12 pub fn, 0 pub type** —
100% invisible to the vaccine. So are `seed.rs` (1,269 LOC), `watchdog.rs`
(1,058), `lifecycle_driver.rs` (the FSM, 695). Every repeat-offender outage —
#574 FSM stall, #559 await-settled, #495b collapse, #748/#776 connection
sharing — lived in these verbs. The build was green through all of them because
the vaccine does not look there.

**The litmus:** a crate whose value is a *type vocabulary* (orchestrator-types) is
well-fenced. A crate whose value is *behavior over time* (the daemon, the FSM
driver) is unfenced by construction. Drift ⟺ under-spec ⟺ verb-heaviness — and the
correlation is mechanical, not coincidental.

## 1. The mechanism already exists — and so does the half-A failure mode

agentry is not missing a method. `spawner.md` is a **completed worked instance**
of the *invariant-harvest methodology* (#660 / #661 / #664):

1. Declare each behavioral contract in prose under
   `#### Operational invariants (not enforced by graph-specs)`.
2. Maintain a `#### Fence-rule roadmap` listing the cypher rules to land,
   one per PR.
3. Land the rules. spawner's three (`arch-ban-inline-container-name`,
   `arch-ban-inline-brief-label`, `arch-ban-podman-outside-spawner`) all shipped
   and live in `.cfdb/queries/` today. spawner *finished* its harvest.

Two facts about the current state expose the gap this RFC closes:

- **10 specs declare `Operational invariants`** (tool_pack, repo_materialization,
  profile, brief_classification, brief_workspace, target_repo, spawner,
  brief_state_stream, brief_lifecycle, brief_contract) — but **only `spawner.md`
  has a `Fence-rule roadmap`.** The other nine are parked at *prose tier* with no
  declared path to a fence.
- **The verb-heavy, zero-type modules** (`daemon.rs`, `seed.rs`, `watchdog.rs`,
  `lifecycle_driver.rs`) have **no `Operational invariants` section at all.** The
  harvest never reached them.
- **`arch-check.sh` carries 6 grep-tier fences** (reaper connection ownership,
  projector connection ownership, `RoleStarted` emission, `dream_listener` stream
  references ×2, `meta_dispatcher` async shape) — text-pattern fallbacks for
  invariants cfdb cannot yet express.

The `Fence-rule roadmap` is a **hand-rolled A→B tracker with no forcing
function.** spawner happened to drain it; daemon never started. Nothing in the
methodology *requires* a declared invariant to progress from prose → fence. That
is precisely the "stop at half A" failure mode — already latent in the doctrine,
on nine specs, today.

## 2. Decision — scale the harvest into a tracked program, and add the forcing function

This RFC does **not** introduce a new mechanism. It (a) generalizes the
invariant-harvest methodology from ad-hoc per-module practice into a
metric-driven program across the verb-heavy crates, and (b) adds the A→B forcing
function the methodology lacks, so harvests cannot stall at prose/grep tier.

REUSE / CREATE ledger (per spec-first discipline):

- **REUSE** — the harvest methodology (#660/#661/#664), the
  `## Operational invariants` + `Fence-rule roadmap` spec convention, the
  `.cfdb/queries/*.cypher` zero-tolerance fence surface, `arch-check.sh` + `arch.yml`
  CI wiring, `/pre-council` (uncovered scar → canonical spec), the
  `doc-self-host-v0` / `agentry-self-host-v0` dogfood topologies.
- **EXTEND** — graph-specs gains one *informational* read (the verb-coverage
  X-ray) that B later promotes to a blocking equivalence level. Same parser, no
  second spec reader.
- **CREATE** — only the enforcement-tier tag and the forcing-function fence rule.
  Both are small and both are justified below; no parallel spec system, no new
  CLI surface, no baseline file.

## 3. Enforcement tiers — the unit the program measures and migrates

Every behavioral invariant declared in a spec's `## Operational invariants`
section carries an explicit **enforcement-tier tag**:

| Tier | Meaning | Blocks merge? | Tool |
|---|---|---|---|
| `prose` | declared, unenforced | no | — |
| `grep` | text-pattern fallback in `arch-check.sh` | yes (CI) | bash grep |
| `cfdb` | mechanized proxy (literal exact-match / call-graph) | yes (CI) | `.cfdb/queries/*.cypher` |
| `graph-specs` | structural verb / transition anchor | yes (CI) | graph-specs (B) |
| `cfdb-hir` | receiver-typed data-flow via `:CallSite + CALLS` | yes (CI) | cfdb-hir Phase B (B) |

The ordering is a strict capability ladder. `prose` enforces nothing. `grep` and
`cfdb` are *today's* mechanizable tiers (A). `graph-specs` and `cfdb-hir` are the
*tool capabilities B delivers* — they drain the invariants that `grep`/`cfdb`
cannot express (control-flow coverage; receiver-typed data-flow such as the
reaper/projector connection-ownership greps).

**A = harvest every verb-heavy module to the highest tier today's tools allow.**
**B = the two tool features (graph-specs verb-anchoring, cfdb-hir CallSite edges)
that let the residual `grep`/`prose` invariants climb to a structural tier.**

## 4. The X-ray — the metric (informational, never a gate)

A read-only `graph-specs report --verb-coverage` subcommand (cross-dogfood into
`yg/graph-specs-rust`) reports, per crate:

- **verb-coverage** — pub fns *not* cited by any spec backtick (the behavioral
  blind spot, e.g. `daemon.rs`'s 12 unanchored fns).
- **tier histogram** — count of declared invariants at each tier. **`grep + prose`
  is the B-debt** — the exact quantity "stopping at half A" would freeze.

Why graph-specs and not a new tool: graph-specs already parses spec prose AND
parses Rust (it merely ignores fns today). A second parser would be a spec
split-brain. Putting the X-ray here makes **A and B the same codebase**, and makes
A→B a documented flag-flip (informational read → per-module blocking equivalence)
rather than a tool migration.

The X-ray runs in `arch.yml` as **informational output only — it never blocks.**
It is therefore *not* a baseline/ratchet/allowlist: there is nothing to bump, no
list of tolerated violations. It is a dashboard whose numbers trend to zero. Until
the subcommand ships, the manual measurement in §0 is sufficient to prioritize the
first contexts.

## 5. The A→B forcing function — the teeth (ratchet-free, code-level)

The methodology's missing piece. Without it, A is the permanent state.

1. **Tier tags are mandatory.** Every bullet in an `## Operational invariants`
   section must end with a tier tag (`[tier: cfdb]`, `[tier: grep #N]`, …). A spec
   with an untagged invariant fails arch-check.
2. **`grep` and `prose` invariants must cite an open `b-migration` issue.** A
   grep-tier fence in `arch-check.sh`, or a prose-tier invariant in any spec, with
   no live `b-migration` issue reference, **fails CI.** Half-A cannot exist
   silently — it is either migrated, or it is a visible, tracked, CI-blocking debt
   line. (Same shape as the existing orphan-TODO ban: `// TODO(#NNNN)` or delete.)
3. **B's definition-of-done is `grep + prose = 0`.** The EPIC closes when the
   X-ray prints zero at those two tiers — every invariant carried structurally,
   and `arch-check.sh`'s bespoke greps deleted. Not before.

This is **not a ratchet.** There is no list of *tolerated* violations that gets
bumped. There is a set of *claimed* modules, each at zero tolerance within its
tier, and a *computed* frontier (unclaimed modules; `grep`+`prose` invariants) that
the X-ray reports. Existing debt is finite and shrinks one PR at a time; new debt
is structurally impossible (new code passes `/work-issue → /gate-contract`, and a
new pub fn in a claimed module is rejected by its tier rule). The frontier moves
one direction only.

## 6. The dogfood loop — agentry harvests agentry

Each context is one unit of work, executed by the fleet, not by the Captain:

1. `/pre-council` the context → a behavioral spec (FSM states/transitions,
   run-loop invariants, data-flow contracts) authored to be graph-specs- and
   cfdb-expressible, with an `## Operational invariants` section, tier-tagged, and
   a `Fence-rule roadmap`.
2. Land the mechanizable invariants as `.cfdb/queries/*.cypher` rules (`cfdb` tier)
   and **delete the corresponding `arch-check.sh` grep** (promote grep → spec-anchored
   rule). Where cfdb cannot express it yet, the invariant stays `grep`/`prose` and
   files its `b-migration` issue (§5.2).
3. Dispatched as briefs into `doc-self-host-v0` (spec/doc) and
   `agentry-self-host-v0` (cfdb rules), one context per PR, each landing at zero
   graph-specs violations for the module it claims. The Captain authors the
   briefs; the cutoff holds.

## 7. Prioritization — the debt map, worst first

| Priority | Target | Tier today | First action |
|---|---|---|---|
| 1 | `daemon.rs` + `lifecycle_driver.rs` (the daemon run loop + FSM driver) | none (no spec) | `/pre-council` → behavioral spec; promote the 2 reaper/projector connection greps + RoleStarted/meta-dispatcher greps to tier-tagged invariants |
| 2 | `watchdog.rs` (1,058 LOC, 0 type) | none | `/pre-council` → behavioral spec |
| 3 | `seed.rs` (1,269 LOC, 0 type) | none | `/pre-council` → behavioral spec |
| 4 | the 9 specs with prose-only `Operational invariants` and no roadmap | `prose` | add `Fence-rule roadmap` + tier tags + `b-migration` issues |
| 5 | `agentry-role-runtime` (123 pub fn) | partial | X-ray-driven harvest |

The 6 existing `arch-check.sh` greps are folded into priorities 1 and into the
relevant specs as `grep`-tier invariants with `b-migration` issues at first touch.

## 8. Cross-dogfood — the two tool features that *are* B

- **B1 — cfdb-hir `:CallSite + CALLS` edges (Phase B).** Promotes receiver-typed
  data-flow invariants (reaper/projector connection ownership) from `grep` →
  `cfdb-hir`. Already on the cfdb roadmap (referenced by `/gate-raid-plan`
  preflight UNAVAILABLE path).
- **B2 — graph-specs verb-anchoring.** Resolves the `module::fn` backticks already
  written in spec prose and enforces (i) every cited fn exists, (ii) every pub fn
  in a claimed module is cited. Promotes control-flow/coverage invariants from
  `prose`/`grep` → `graph-specs`. The X-ray (§4) is its informational precursor.

A→B completes when B1 + B2 have landed *and* every invariant has been promoted off
`grep`/`prose` — measured by the X-ray, not asserted.

## 9. Execution order

1. Council ratifies this RFC.
2. EPIC filed: "Verb-coverage harvest" with the §7 priorities as child issues, the
   §4 X-ray cross-dogfood, and the §8 B1/B2 cross-dogfood as tracked children.
3. Land the §5 forcing-function fence (tier-tag requirement + `b-migration`
   citation rule) — one PR, zero existing violations (every current grep/prose
   invariant gets its tag + issue in the same PR).
4. Harvest priority 1 (daemon/FSM) via the §6 dogfood loop.
5. Burn down. EPIC closes on X-ray `grep + prose = 0`.

## 10. What this RFC explicitly does NOT do

- It does not add a baseline, ratchet, allowlist, or ceiling file.
- It does not build a second spec parser.
- It does not have the Captain author specs or cfdb rules directly — those are
  dogfooded as briefs.
- It does not block on B: A delivers fenced behavioral invariants with today's
  tools; B is tracked, forced, and measured, but the program delivers value at
  every step before B lands.
