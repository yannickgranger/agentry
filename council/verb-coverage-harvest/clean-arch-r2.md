# Clean-Architecture lens — R2 (critique draft + defend/concede the fork)

Author: clean-arch lens. Phase 2. I read the draft RFC and the ddd/rust-systems/solid r1s.

## 1. THE CONTESTED FORK — I CONCEDE on provenance; the division survives, relocated

My R1 said the X-ray "belongs IN cfdb" because "cfdb already holds both halves:
`:Item{kind:fn}` + `:Concept` + `CANONICAL_FOR`." rust-systems challenged the spec half.
**rust-systems is right and I was wrong on the load-bearing fact. Verified:**

- **agentry has NO `.cfdb/concepts/` directory** (`ls .cfdb/concepts/` → absent). cfdb's
  `:Concept` / `CANONICAL_FOR` / `LABELED_AS` nodes are materialized ONLY by the
  `enrich-concepts` pass, which "TOML scan[s] `.cfdb/concepts/*.toml`" (cfdb README:194, :213
  "`cfdb-concepts` … reads `.cfdb/concepts/<context>.toml`"). With no TOML, **cfdb materializes
  zero `:Concept` nodes for agentry.** My R1 premise was empirically false.
- **cfdb never parses `specs/concepts/*.md`.** The only consumer of `specs/concepts/` in agentry
  is `graph-specs check --specs specs/concepts/ --code crates/` (`arch-check.sh:15`). Neither
  `arch-check.sh` nor `arch.yml` ever runs `cfdb enrich-concepts`.
- The cfdb-README:232 line I leaned on ("every public type, trait, **and top-level function**
  gets a `## Name` heading") describes **cfdb's OWN repo** (`cfdb-core.md`, `cfdb-query.md`),
  parsed by **graph-specs**, NOT by cfdb. It is a different repo's dogfood, and it is
  graph-specs doing the reading there too. So even cfdb's own verb-coverage is a graph-specs
  capability, not a cfdb one — which actually *reinforces* rust-systems's position.

**Conclusion: there must be exactly one parser of `specs/`, and it is graph-specs's.** Sourcing
the spec-half of the X-ray from cfdb would require either (a) standing up a parallel
`.cfdb/concepts/*.toml` concept source = a second concept authority that drifts from
`specs/concepts/*.md` (split-brain, exactly rust-systems §4 and ddd §1), or (b) a new markdown
re-parser = the second spec parser CLAUDE.md forbids. I concede: **the verb-coverage X-ray join
lives in graph-specs**, which is the only tool that reads `specs/`.

### Does my measurement≠prevention division still hold? YES — it relocates, it does not collapse.

The paired-tool doctrine (archaeology 08: "cfdb = X-ray detect existing debt; graph-specs =
vaccine prevent new drift") is about **role**, not about which binary computes a given set
difference. The division survives intact, with one correction to where the *join* runs:

| Half | Role | Where it lives (CORRECTED) | Why |
|---|---|---|---|
| **Code facts** — "what `pub fn` exist in crate C" | input to the X-ray | **cfdb `:Item{kind:fn}`** OR graph-specs's Rust reader (which already AST-walks and merely *drops* `fn`) | both can enumerate fns; this half was never contested |
| **Spec facts** — "which verbs does a spec cite" | input to the X-ray | **graph-specs markdown reader ONLY** | single spec-parser invariant |
| **The JOIN** — `code_fns − cited_verbs` (the X-ray number) | MEASUREMENT (informational) | **graph-specs** (it is the only thing that holds the spec half; have it ask cfdb for the code half via locked facts, OR collect `pub fn` in its own Rust reader) | the join must run where the spec-half lives, to avoid a second `specs/` parser |
| **The FENCE** — "this PR deleted a cited verb / added an uncited pub fn in a claimed module" | PREVENTION (blocking) | **graph-specs Signature/verb-anchoring level** (turned on per-context) | the vaccine blocks at PR time; it is graph-specs's job |

So: **measurement and prevention remain doctrinally distinct (X-ray vs vaccine), and they now
happen to run in the SAME binary (graph-specs)** — which the draft §4 already argues is a
*feature* ("makes A and B the same codebase … A→B a documented flag-flip"). cfdb's role narrows
to what it uniquely owns: the code-fact source for the fn list, and — separately — the
receiver-typed data-flow track (the reaper/projector greps), which is a cfdb-HIR extension and
NOT a graph-specs concern. **rust-systems §4a/4b and I now agree completely.** I withdraw "the
X-ray belongs in cfdb"; the corrected position is "the X-ray's spec half and the join belong in
graph-specs; cfdb supplies the code-fact fn list and owns the disjoint data-flow track."

What does NOT change from my R1: the join must NEVER run in `arch-check.sh` (a bash re-parse of
specs = the third parser), and no new standalone tool re-greps `specs/` (rust-systems §5 HIGH
hazard). Those positions stand and are strengthened by the provenance finding.

## 2. DRAFT §9 EXECUTION ORDER — step 3 IS the horizontal burger I warned against

Draft §9 step 3: *"Land the §5 forcing-function fence … one PR, zero existing violations (every
current grep/prose invariant gets its tag + issue in the same PR)."*

**This is a horizontal slice and it is forbidden.** It is the "tag layer across ALL contexts in
one PR" move — it touches 10 specs' Operational-invariant sections + all 6-8 `arch-check.sh`
greps + files N `b-migration` issues, in a single PR, *before any one context is actually
fenced*. That is exactly the "add verb headings to all specs first" burger from my R1 §1. It
also manufactures the stated-vs-enforced split-brain ddd §1 names: after step 3 you have 10
specs full of `[tier: prose]` tags and `b-migration` issue refs, and **nothing is more enforced
than before** — the tags are bookkeeping, not fences. The forcing-function "teeth" (§5.2: "grep
+ prose invariants must cite an open `b-migration` issue") with no per-context fence behind it
is a CI gate that checks *issue-citation hygiene*, not *behavior*. It is enforcement theater
landing a PR-wide before the first real vertical slice.

### Corrected vertical execution order

Make the forcing function arrive **with the first context, not before all of them**. The tier
discipline becomes a per-slice deliverable, proven on one context, then required of the next:

1. Council ratifies the RFC + the converged locus mechanism (§3 below).
2. EPIC filed. Children = one-per-bounded-context harvest slices (NOT one-per-artifact-layer),
   ordered worst-drift-first, plus the graph-specs verb-anchoring feature (B2) and the cfdb-HIR
   data-flow feature (B1) as cross-dogfood children.
3. **First vertical slice — `brief_lifecycle` (the keystone, §4):** ONE PR delivers, end-to-end,
   for THAT ONE context: (a) its already-written prose invariants gain the converged locus tag
   (§3); (b) the mechanizable ones land as `.cfdb/queries/*.cypher` and the corresponding
   `arch-check.sh` greps are deleted; (c) the residual prose/grep invariants cite their
   `b-migration` issue; (d) the referential-integrity meta-check (§3) lands **scoped to this
   context's invariants** and passes. After this PR, deleting a `brief_lifecycle` invariant or
   its fence FAILS CI. That is observable end-to-end behavior — the vertical slice.
4. **The forcing function generalizes by precedent, not by a big-bang PR.** Once slice 3 proves
   the locus + meta-check, each subsequent context-slice PR adopts the same shape; the meta-check
   widens to cover each newly-claimed context as it lands. The "every invariant must be tagged"
   global gate flips to mandatory only AFTER the last context is claimed (so it never blocks a
   half-migrated corpus). Until then it runs **informational** (the draft §4 X-ray dashboard
   trends to zero) — measuring the frontier, not gating a burger.
5. Burn down context-by-context. EPIC closes when the X-ray reports `grep + prose = 0` AND every
   context is claimed (draft §5.3, unchanged — that DoD is correct).

The one-line correction: **the forcing function is a per-slice obligation enforced by precedent
and a widening meta-check, NOT a corpus-wide tagging PR that precedes the first fence.** Same
teeth, sliced vertically.

## 3. THE FOUR NAMES FOR ONE MECHANISM — converged single form

Four lenses independently invented the same thing:
- **me (R1):** each invariant bullet declares an `enforced by: <locus>`.
- **ddd (r1 §4-5):** typed `INV-<context>-*` anchor; `#### Fence status` line; bidirectional
  rule↔invariant referential-integrity check in CI.
- **solid (r1 §6):** tier as a *contract* (`(name)->result` facade), per-fence files with the
  cypher header discipline, partitioned by bounded context, + a coverage meta-gate.
- **draft §3:** `[tier: <prose|grep|cfdb|graph-specs|cfdb-hir>]` tag per invariant bullet.

These are one mechanism. Do not let it ship as four encodings. **Converged single form:**

> **Each behavioral invariant is a single canonical record: a bullet in its owning context's
> spec under `#### Operational invariants`, carrying a stable anchor `INV-<context>-<slug>` and a
> `tier:` field. Every fence (cypher rule, grep, type) back-links to exactly one `INV-<context>-*`
> anchor in its header. CI runs ONE referential-integrity meta-check: every `fenced`-tier anchor
> resolves to a fence that back-cites it, and every fence back-cites an anchor that exists.**

Mapping the four names onto the one form (so nobody re-encodes):
- **Owning context (ddd's central demand):** the anchor PREFIX `INV-<context>-` IS the ownership
  declaration. `<context>` = the spec basename. This satisfies ddd §1's "make ONE artifact the
  canonical owner." The canonical owner is the spec bullet; cypher/grep/type are *projections*.
- **Tier (draft §3 / solid §2):** a `tier:` field ON the anchor — `prose | grep | cfdb |
  graph-specs | cfdb-hir`. solid is right that a tier *enum in Rust* would be leaky (OCP/ISP
  violation); the tier is **metadata on the spec bullet**, never a code type. The capability
  ladder (draft §3) is the ordering on this field.
- **Back-link (my `enforced by:` / ddd's bidirection / solid's header discipline):** the FENCE
  cites `INV-<context>-<slug>` in its header (cypher rules already carry rich headers — e.g.
  `arch-ban-podman-outside-spawner.cypher:7` "Spec source:"); the INVARIANT cites its fence in
  the `tier:`/fence field. Bidirectional. solid's grep-promotion (greps become files with the
  same header) is what lets a grep carry the back-link too.
- **The meta-check (ddd §5 / solid §6.5):** ONE CI check, expressible as a cfdb-style negative
  rule ("dangling invariant↔fence link = violation") — it dogfoods the very pattern. This is the
  referential-integrity gate; it is NOT the verb-anchoring gate (that's graph-specs B2). Keep
  them distinct: meta-check = "every claimed invariant has a live, back-linked fence"; B2 =
  "every cited verb exists and every pub fn in a claimed module is cited."

This converged form is **EXTEND on the existing spec convention** (spawner.md already has the
section + roadmap), not a new artifact type. No `INV-*` registry file, no tier enum, no fourth
encoding. The anchor lives inline in the spec; the back-link lives inline in the fence header.

## 4. DRAFT §7 PRIORITY-1 (daemon spec) — CONFIRMED WRONG; keystone is brief_lifecycle

Draft §7 priority-1 is "`daemon.rs` + `lifecycle_driver.rs` … `/pre-council` → behavioral spec."
ddd §2 and I both reject a `daemon.md`. **Confirmed, and the evidence is decisive:**

- daemon.rs is **unowned glue spanning ≥6 bounded contexts** (ddd §2 table, verified against
  `daemon.rs` fn names: `dol_on_brief_terminal`:2043 → dreaming; `finalize_shipped_team`:1826 →
  outcome; `resolve_repo_for_brief`:2497 → repo_materialization; `mint_permit`:2464 → permits +
  spawner; `resolve_rework_target`:2451 → brief_lifecycle walker). A `daemon.md` would CREATE a
  bounded context for glue and DUPLICATE six existing contexts' concepts — a CREATE that fails
  every prong of CLAUDE.md's spec-first CREATE bar. **Glue is not a context.** This is the same
  clean-arch composition-root point from my R1: the daemon is the composition root that wires
  contexts; you don't give the composition root its own domain spec.
- Therefore daemon.rs's invariants must be **attributed to their owning context's existing spec**
  and harvested THERE. The daemon's *decomposition into context-conformist modules* is a
  precursor (ddd §4), and it is a clean-arch/rust-systems call on HOW — but the harvest unit is
  the context, never the file.

### The correct FIRST vertical slice (clean-arch keystone): `brief_lifecycle`

`brief_lifecycle.md` is the keystone for three reasons, all verified:
1. **It already carries the most unfenced prose invariants — ~9-11 of them, fully authored**
   (`brief_lifecycle.md:392-521`: FSM-rejects-no-events-silently, late-event fence,
   topology-root-derived, empty-downstream-sink, role-name→kind mapping, L-1/L-2 entry-transition,
   reaper transition). Harvesting it is *minimal authoring, maximal coverage* — the invariants are
   written; the slice turns them into anchored, back-linked fences. spawner.md is DONE and is the
   template; brief_lifecycle is the READY next one.
2. **It is a real bounded context with a real H1 owner** (`brief_lifecycle.md:1-33` "the position
   of a brief inside its end-to-end shipping pipeline") — unlike daemon.rs which has none. The
   harvest boundary coincides with the context boundary, exactly as it did for spawner (ddd §2's
   "spawner worked because one context = one file = one aggregate"). brief_lifecycle's FSM lives
   in `orchestrator-types/src/lifecycle.rs` (pure) + `lifecycle_driver.rs` (driver) — the
   highest-value verbs (`derive_entry_node`, `projector_task`, `emit_terminal_verdict`) sit here.
3. **Four of the six `arch-check.sh` greps are brief_lifecycle/FSM invariants** (RoleStarted-emit
   `:87`, dream_listener relay `:105`/`:120`, and the reaper/projector connection greps `:50`/`:69`
   are FSM-driver data-flow). The first slice can promote the expressible ones to cypher and
   file `b-migration` issues for the receiver-typed ones — demonstrating the full tier ladder on
   one context. (The dream_listener greps actually belong to `dreaming.md` per ddd §2 — so the
   slice also exercises the "attribute to owning context, not to the file" discipline live.)

So: **keystone = harvest `brief_lifecycle` (its already-written invariants → anchored,
back-linked, tiered fences), NOT author a `daemon.md`.** The daemon decomposition is a parallel
precursor track that feeds invariants into brief_lifecycle / dreaming / outcome / etc. as it
peels concerns out of the glue.

## 5. COMPOSITION ROOT — does any draft element grow a rival orchestrator?

**Mostly clean, with one watch-item.** The seam (`arch.yml:93` → single `bash scripts/arch-check.sh`)
is preserved by the draft, and solid §2/§4 correctly identify it as the one DIP boundary CI
depends on. No draft element proposes a second CI entry point. Good.

Two things to hold the line on:
- **The X-ray subcommand (draft §4: `graph-specs report --verb-coverage`) must run AS A STEP
  INSIDE arch-check.sh** (or as an out-of-band on-demand report), never as a rival
  `verb-coverage.sh`. The draft says it "runs in `arch.yml` as informational output" — acceptable
  IF it's a step in the existing script, not a parallel workflow. Confirm it's wired through the
  one composition root.
- **solid's "promote greps to first-class files" (`.cfdb/verb-rules/<context>/*.sh`) must keep the
  runner as the single fan-out point.** solid §2 gets this right (runner loops over the files like
  it already loops over `.cfdb/queries/*.cypher`). The risk is the verb-rules dir growing its OWN
  mini-runner; it must not — `arch-check.sh` stays the one orchestrator, gaining one more glob
  loop, not a delegated sub-script. This is the same "no rival orchestrator" point from my R1 §3.

Net: arch-check.sh remains the single composition root. The converged locus mechanism (§3) and
the X-ray (§1) both plug into it; neither forks it.

## 6. Residual dissents / non-negotiables for synthesis

1. **Concede recorded:** X-ray spec-half + join live in graph-specs (the sole `specs/` parser),
   not cfdb. My R1 "in cfdb" claim is withdrawn. Measurement≠prevention survives as role-distinct
   X-ray-vs-vaccine, now co-located in graph-specs.
2. **Non-negotiable (with rust-systems):** exactly one `specs/` parser. No `.cfdb/concepts/*.toml`
   shadow concept source, no bash re-parse in arch-check.sh, no standalone verb-X-ray tool.
3. **Non-negotiable (with ddd):** no `daemon.md`. Glue is not a context. Invariants attribute to
   owning context specs; keystone slice = `brief_lifecycle`.
4. **Non-negotiable (vs draft §9):** the forcing function arrives per-slice (vertical), enforced
   by precedent + a widening meta-check, NOT as a corpus-wide tagging PR (§9 step 3 = burger).
5. **Convergence demand:** the four names (enforced-by / INV-anchor / tier-contract / tier-tag)
   ship as the ONE form in §3 — anchor `INV-<context>-<slug>` + inline `tier:` field +
   bidirectional fence back-link + one referential-integrity meta-check. Reject any PR that
   introduces a second encoding (a tier enum in Rust, an `INV` registry file, a parallel manifest).
6. **Agree with solid:** the real unabstracted-parallel-implementation is the 6 inline greps, and
   the data-flow track (reaper/projector connection ownership) is a cfdb-HIR extension distinct
   from verb-anchoring — verb-anchoring does NOT retire those greps; only cfdb receiver-type does.
   Don't oversell B2.
