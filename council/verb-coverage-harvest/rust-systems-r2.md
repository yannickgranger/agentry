# Rust-Systems / Tooling-Reality Lens — Round 2 (critique + fork adjudication)

I am the deciding lens on the contested fork (where the drift X-ray lives). I resolved it
**empirically by interrogating the pinned cfdb binary** (`~/.cargo/bin/cfdb`, `cfdb 0.4.1`,
rev `0d97e1b` per `.cfdb/cfdb.rev`) — `schema-describe`, the subcommand help, and a live query
against the committed `.cfdb/db-local` keyspace. Not from docs, not from intuition.

---

## 1. THE FORK — VERDICT: graph-specs wins. clean-arch's premise is factually false.

clean-arch r1 §2 (line 117) places the X-ray IN cfdb, on the claim that "cfdb ALREADY ingests
both halves: it has `:Item{kind:"fn"}` (code) and `:Concept` + `CANONICAL_FOR` (the concept
dictionary). cfdb's OWN dogfood gives 'every public type, trait, **and top-level function** a
`## Name` heading'." The load-bearing assertion is: **cfdb's `:Concept` node gives you the spec
side of the coverage join.** I tested that assertion against the actual tool. It is wrong, four
ways:

### Deciding fact A — `:Concept` is sourced from `.cfdb/concepts/*.toml`, NOT from `specs/concepts/*.md`
`cfdb enrich-concepts --help` (verbatim): *"Materialize `:Concept` nodes from
`.cfdb/concepts/<name>.toml` declarations and emit `LABELED_AS` + `CANONICAL_FOR` edges."* The
`--workspace` flag: *"Workspace root whose `.cfdb/concepts/*.toml` files to read."* So `:Concept`
is **cfdb's own TOML-declared overlay**, a *second, independent concept source*. `schema-describe`
confirms: `:Concept` = *"An overlay label assigned to items by concept rules (RFC §6.1 — Layer 2
enrichment)."* `CANONICAL_FOR` = *"An Item is the designated authoritative implementation of a
Concept"* — Item→Concept(from TOML), with **no edge to any markdown spec**. This is exactly the
split-brain I said I'd dissent against in r1: using cfdb's `:Concept` for the spec half means the
coverage metric is computed against a `.cfdb/concepts/*.toml` dictionary that is a SECOND concept
declaration parallel to `specs/concepts/*.md`. Two concept sources = one future bug, by CLAUDE.md's
own split-brain test.

### Deciding fact B — agentry has NO `.cfdb/concepts/` directory, so there are ZERO `:Concept` nodes
`ls .cfdb/concepts/` → *"No such file or directory."* And the live query against the committed
keyspace is dispositive:
```
$ cfdb query --db .cfdb/db-local --keyspace agentry 'MATCH (c:Concept) RETURN c.name LIMIT 20'
{ "rows": [], "warnings": [{ "kind": "UnknownLabel",
  "message": "unknown node label: Concept", "suggestion": "did you mean `Context`?" }] }
```
`:Concept` is an **unknown label** in agentry's actual fact graph. clean-arch's "cfdb already holds
both halves" is empirically false: it holds the code half (`:Item{kind:fn}` queries fine) and
**nothing** of the spec half. There is no concept dictionary in cfdb for agentry to join against.

### Deciding fact C — `enrich-concepts` is a Phase A STUB at the pinned rev
The subcommand description ends: *"Phase A stub — implementation lands in #43 slice 43-F (issue
#109)."* Even if agentry authored `.cfdb/concepts/*.toml`, the pinned cfdb (`0d97e1b`) does not
materialize `:Concept` nodes from it. The capability clean-arch's design rests on does not exist in
the binary CI installs.

### Deciding fact D — cfdb's ONLY markdown-scanning verb deliberately excludes `specs/`
The closest cfdb gets to reading prose is `enrich-rfc-docs`: *"scan `docs/rfc/*.md` and
`.concept-graph/*.md`."* Its `--workspace` help: *"`docs/**/*.md` and `.concept-graph/*.md`."*
`specs/concepts/` is **not** in scope (and it too is a Phase A stub, #107). So no cfdb verb, present
or stubbed, parses the spec corpus that graph-specs owns.

### Conclusion of the fork
**The spec half of the verb-coverage join can only come from parsing `specs/concepts/*.md`, and
graph-specs is the ONLY tool that does that** (`specs/dialect.md:14-23`, `arch-check.sh:15`). If the
X-ray reads cfdb's `:Concept`, it is reading a *different, empty, TOML-sourced* concept set — that
is not "no second parser," it is *a second concept source that doesn't even exist yet*. To make
clean-arch's design work you would have to (1) author `.cfdb/concepts/*.toml` mirroring every
`specs/concepts/*.md` heading — a hand-maintained second spec — and (2) bump `cfdb.rev` past #43
slice 43-F. Both are strictly worse than reusing graph-specs's existing, live spec reader.

**graph-specs wins. The X-ray lives in graph-specs (its two existing readers — the markdown concept
reader + the Rust reader extended to collect `pub fn` — diffed). cfdb supplies the code-fact half
only IF graph-specs's own Rust reader is judged insufficient, which it is not (it already walks the
same AST).** I hold my r1 position; the empirical check strengthens it.

*(Narrow concession to clean-arch: their X-ray-vs-vaccine division of labor — "cfdb detects existing
debt, graph-specs prevents new drift" — is doctrinally right and matches `08-paired-tools.md:11`.
But the coverage X-ray is not a generic debt scan over code shape; it is specifically a
spec-citation gap, and the citation set is spec-sourced. The right reading of the X-ray/vaccine
split here is: graph-specs computes the coverage report in an `--informational` mode (X-ray
behavior) AND enforces it in a blocking mode (vaccine behavior) — same parser, two exit policies.
cfdb's role is the receiver-typed data-flow tier it uniquely can grow, not the spec-citation join.)*

---

## 2. Critique of the draft RFC

The draft is strong and largely correct on the tooling reality. It correctly identifies the
noun-vaccine blind spot (§0), correctly REUSEs the spawner harvest methodology (§1-2), and — to its
credit — **§4 puts the X-ray in graph-specs, not cfdb** (line 122: `graph-specs report
--verb-coverage`), with the right justification (line 130-132: "graph-specs already parses spec
prose AND parses Rust… A second parser would be a spec split-brain"). **On the contested fork, the
draft already agrees with me, not with clean-arch.** My adjudication ratifies the draft's §4 against
clean-arch's r1.

### 2a. §4 X-ray placement — HOLDS under my fork verdict. ✅
The draft's §4 is correct and now empirically defended. One refinement: the draft says graph-specs
"merely ignores fns today" (line 131). Confirmed against `specs/dialect.md:42` ("`impl` blocks,
`fn`, `const`… ignored") — so collecting `pub fn` is an *additive* node-kind the Rust reader
currently drops, exactly the small change I scoped in r1. The draft should state explicitly that
this is a `yg/graph-specs-rust` change at rev `ecaedb9` (`.cfdb/graph-specs.rev`), additive, not a
rewrite — see 2c.

### 2b. §8 B1/B2 split — CORRECT, and the 6 greps need B1 not B2. ✅ (confirmed empirically)
The draft's §8 maps:
- **B1 = cfdb-hir `:CallSite + CALLS` edges** → retires receiver-typed data-flow greps.
- **B2 = graph-specs verb-anchoring** → retires control-flow/coverage `prose`/`grep`.

I verified the 6 `arch-check.sh` greps (`:50-145`) against the cfdb schema to confirm which B each
needs:

| Grep (arch-check.sh) | What it asserts | Retired by |
|---|---|---|
| reaper dedicated-conn (`:60`) | `RedisInventory::new` not built from `conn.clone()` | **B1** — receiver-typed data-flow; `:CallSite.callee_path`="new" has no receiver type (the exact limit at `arch-ban-podman-outside-spawner.cypher:27-35`) |
| projector dedicated-conn (`:79`) | `projector::run` not spawned with `conn.clone()` | **B1** — same data-flow shape |
| RoleStarted-emit present (`:99`) | a match arm emits `BriefEvent::RoleStarted` | **neither cleanly** — "this arm emits this variant" is control-flow inside a fn body; B2 verb-anchoring checks fn *existence/citation*, not *intra-body emit*. Honest answer: stays grep, or needs a cfdb `:Emit`/control-flow node beyond B1's call edges. The draft over-promises if it implies B2 retires this. |
| dream_listener no-XADD (`:113`) | a file must NOT reference a stream-key literal | **cfdb TODAY** — this is a `:Literal` file-scoped ban (same shape as podman); it should be a `.cypher` rule now, not a grep. The draft's §6.2 ("promote grep → spec-anchored rule") covers it; flag it as the *easiest* immediate promotion. |
| dream_listener triggers-emit (`:124`) | file MUST reference a stream-key literal | **cfdb TODAY** (presence form of the `:Literal` ban) — same as above. |
| synthesize_meta_brief non-async (`:139`) | a fn must not be `async` | **B2-adjacent** — needs an `async` attribute on `:Item`. cfdb's `:Item` schema today has `kind`, `cfg_gate`, `impl_trait`… but **no `is_async`** (verified in `schema-describe`). So this is neither B1 nor B2 as drafted; it needs either a cfdb `:Item.is_async` attr OR solid's structural-type fix (see 2e). |

**Net on §8:** B1 correctly owns the 2 connection-ownership greps (the canonical receiver-typed
case). But the draft is too tidy in implying B1+B2 retire all 6. Two greps (dream_listener pair) are
**cfdb-expressible TODAY** and should drop to `.cypher` immediately (not wait for B). One
(RoleStarted-emit) needs control-flow modeling **beyond** B1's call edges. One (async-shape) needs a
new `:Item` attribute **or** solid's type-law fix. The draft's §5.3 DoD ("`grep + prose = 0`… every
invariant carried structurally, and arch-check.sh's bespoke greps deleted") is therefore **achievable
but not solely via B1+B2** — at least one grep (RoleStarted emit) likely stays unless a control-flow
node lands, and the async one is better killed structurally than fenced. **Recommend the draft
soften §5.3/§8 to: "every grep either promotes to cfdb/graph-specs OR is deleted by a structural type
fix (solid's tier-3) OR carries a named, tracked retirement condition" — don't assert B1+B2 alone
zero the greps.**

### 2c. verb-anchoring additive + `- verb:` opt-in — CONFIRMED, and the draft should say so explicitly
The draft (§3 tier table, §8 B2) treats verb-anchoring as a graph-specs capability but does not
nail down the lockstep hazard I raised in r1. Confirmed facts:
- The Rust reader already walks the AST and discards `fn` (`dialect.md:42`). Adding `pub fn`
  collection is additive (one node kind), not a rewrite — it lives in `yg/graph-specs-rust` @
  `ecaedb9`.
- **The `.cfdb/graph-specs.rev` lockstep hazard is real and the draft does not address it.** The
  moment B2 lands in graph-specs and agentry bumps `graph-specs.rev`, every spec without verb
  citations would either (a) be silently fine if the check is opt-in, or (b) explode if the check is
  global. **Recommendation (REUSE the draft's own "one rule per PR" discipline, §1 / .cfdb/README):
  make the verb check OPT-IN per spec** — a spec with no `- verb:` bullets / no `### verb` headings
  stays Level-1-only, exactly as today. Verbs get added context-by-context, one PR each. This makes
  the `graph-specs.rev` bump **non-breaking** (the new reader simply collects more, enforces nothing
  until a spec opts in) and matches clean-arch's "turn on per-context as each context completes its
  harvest" (clean-arch r1 §2 verdict). The draft should add this as an explicit clause in §4 or §8;
  without it, the rev bump is a flag-day.

### 2d. The §3 tier ladder is sound; one tier label is misleading
The draft's tier table (§3) lists `graph-specs` and `cfdb-hir` as B-tiers. Correct. But the row
`cfdb` ("mechanized proxy (literal exact-match / call-graph)") conflates two cfdb capabilities of
very different maturity: `:Literal` exact-match (live, 7 rules) and `:CallSite+INVOKES_AT` caller-qname
scoping (live, 4 rules) are TODAY; `:CallSite + CALLS` receiver-typed edges (B1/cfdb-hir) are NOT. The
draft separates the latter into `cfdb-hir` correctly, but a reader could think "call-graph" in the
`cfdb` row already means data-flow. **Recommend: relabel the `cfdb` row "literal / callee-name +
caller-qname (no receiver type)" to make the ceiling visible inline** — it is the single most
misunderstood fact (clean-arch misread it as "cfdb has the join").

### 2e. solid's structural-type tier (tier-3) — mechanizable and CHEAP for the async case; has a hidden cost elsewhere
solid r1 §6.2 proposes: where a verb invariant can be made a *type* (illegal-states-unrepresentable),
do that FIRST — e.g. replace the `synthesize_meta_brief` non-async grep with a
`fn(FailedBriefId, TargetRepo) -> Brief` type alias that cannot name `ConnectionManager`.

**Rust-systems assessment:**
- **For the async/composer case: YES, cheap and correct.** A pure `fn` type alias (or a `PureComposer`
  newtype wrapping `fn(FailedBriefId, TargetRepo) -> Brief`) genuinely makes "touches Redis"
  unrepresentable — the signature cannot name `ConnectionManager`, and `async fn` desugars to
  `impl Future`, which the alias's non-future return type rejects at compile time. This deletes
  grep #6 (`arch-check.sh:139`) with zero runtime cost and zero new tool capability. It is strictly
  better than fencing — the compiler is the fence, no `.rev` bump, no schema growth. **Endorse for
  this case.**
- **Hidden cost #1 — it does NOT generalize to the data-flow greps.** The reaper/projector
  "dedicated connection, not a clone" invariant (greps #1/#2) cannot be a newtype cheaply:
  `ConnectionManager` is a foreign type (redis crate), so you cannot make "this connection is
  dedicated vs cloned" a type distinction without a newtype wrapper threaded through every
  construction site — and the orphan rule blocks `impl SomeMarker for ConnectionManager`. You would
  have to introduce an agentry-owned `DedicatedConn(ConnectionManager)` newtype and route the reaper's
  entire construction path through it. That is a real refactor with cascade risk
  (`feedback_brief_sizing`: type changes that cascade across >3 files fail coder self-review). Doable,
  but NOT "cheap" — it is its own harvest slice, not a free win. solid's "do tier-3 FIRST" should be
  read as "FIRST *where the type boundary is agentry-owned*"; for foreign-type data-flow it is the
  expensive option and B1 (cfdb-hir) may be the leaner fence.
- **Hidden cost #2 — newtypes can REGRESS graph-specs coverage if done carelessly.** A `pub struct
  DedicatedConn(...)` or `pub type PureComposer = ...` is a new `pub type` → graph-specs Level-1
  immediately demands a `## DedicatedConn` / `## PureComposer` heading in some spec, or `graph-specs
  check` goes non-zero. So every structural tier-3 fix is *also* a spec edit (add the concept
  heading). That is fine and even desirable (it pulls the invariant INTO the noun vaccine) — but the
  draft/solid should note it so a tier-3 brief doesn't land red. This is a *feature* (the type fix
  auto-enrolls in the existing vaccine) but it must be sequenced in the same PR.

**Net on solid's proposal:** adopt tier-3 for the async-composer grep (cheap, deletes a grep, the
compiler fences it). Do NOT mandate tier-3 first for the foreign-type data-flow greps — there the
newtype is an orphan-rule-constrained cascade, and B1 is likely leaner. And note that every tier-3
type addition is a same-PR spec edit (it enters Level-1 equivalence).

---

## 3. Second-parser / second-fact-extractor risks across all four artifacts (dissent flags)

1. **clean-arch's cfdb-`:Concept` X-ray = a second concept source (DISSENT, resolved §1).** Empirically
   it would require authoring `.cfdb/concepts/*.toml` parallel to `specs/concepts/*.md` — a second
   hand-maintained spec — and bumping past a Phase-A stub. This is the split-brain, not the avoidance
   of it. The draft's §4 (X-ray in graph-specs) is correct; clean-arch's §2 row 1 is wrong.

2. **clean-arch's "arch-check.sh bash join" strawman (AGREE it's wrong, for the same reason).**
   clean-arch r1 §2 row 3 correctly rejects a bash spec/code join in arch-check.sh as a parser
   split-brain. I agree — but note their preferred alternative (cfdb) has the *same* defect for a
   different reason (§1). The only non-split-brain home is graph-specs.

3. **ddd's `INV-<context>-*` anchor ledger + bidirectional CI link (§4-5) — endorse, NO second parser.**
   ddd's mechanism (typed invariant anchors in spec h4, every cypher rule back-cites its
   `INV-<context>-*`, a CI check for referential integrity) is sound AND does not add a parser: the
   integrity check is itself a `grep`/`cypher` over rule-header text ↔ spec-anchor text, not a new
   spec semantics parser. It is complementary to verb-anchoring (ddd fences rule↔invariant
   traceability; B2 fences fn↔spec-citation). **One caution from the tooling reality:** ddd's
   "extend graph-specs to Level-3 (Relationship) for the verb layer" (§4.5 option a) is a BIGGER lift
   than B2 verb-anchoring — Level-3 needs the `- emits:`/`- returns:` relationship reader to actually
   *diff* edges against `RETURNS`/`CALLS` in the code graph, and today `returns:`/`implements:` bullets
   = 0 in the corpus (r1 finding). B2 (does this cited fn exist / is every pub fn cited) is the
   cheaper first step; Level-3 relationship-diffing is a later tier. Sequence B2 before Level-3.

4. **ddd's "decompose daemon.rs before harvest" (§2, §4.4) — rust-systems STRONG AGREE, and it's a
   prerequisite for the X-ray to be meaningful.** daemon.rs is 2,643 LOC / 0 pub types / 31 verb-fns
   spanning ≥6 contexts (ddd's table is accurate; I verified the fn list in r1). A per-crate verb
   X-ray over `orchestrator-runtime` would attribute all 31 daemon fns to one crate with no owning
   spec — the coverage number would be a meaningless lump. The X-ray's "pub fns not cited by any spec"
   is only actionable once each verb sits in a module conformist to ONE owning context (so its spec
   citation has a home). **Tooling consequence the draft misses:** the X-ray should partition by
   *bounded context* (ddd) / *crate-region* (clean-arch), not flat per-crate, and that partition is
   only clean post-decomposition. Recommend the draft's §7 priority-1 explicitly sequence
   daemon-decomposition (extract dispatch/reaper/projector/dol-composition into context-conformist
   modules) as a precursor to its verb harvest, per ddd §4.4 — the draft's §7 priority-1 currently
   says "promote the greps" but does not name the decomposition.

5. **solid's "promote 6 greps to first-class `.cfdb/verb-rules/*.sh` files" (§2/§6.4) — PARTIAL
   DISSENT.** solid wants the greps drained into self-describing shell files behind the runner
   contract. That improves the greps *as greps* (CRP/CCP/REP), but it risks **entrenching a fourth
   fact-extractor** (bash byte-grep) as a permanent tier rather than a transitional one. Two of the
   six greps (dream_listener pair) are `:Literal`-expressible in cfdb TODAY (§2b) — promoting them to
   `.sh` files instead of `.cypher` rules moves them sideways into a nicer-looking dead end, not up
   the capability ladder. **Reconcile: solid's first-class-file discipline is right for greps that are
   GENUINELY inexpressible today (RoleStarted-emit), but the dream_listener pair should go straight to
   `.cypher`, and the async one to a type (solid's own tier-3). Don't formalize a bash tier for things
   that have a real home.** solid's transitional-header discipline (every grep names the cfdb feature
   that retires it — modeled on `podman-outside-spawner.cypher:90-94`) is excellent and should be
   adopted regardless.

---

## 4. Tool-capability table (updated from r1, now empirically grounded by schema-describe)

| # | Invariant class | Example | Mechanizable TODAY | Needs |
|---|---|---|---|---|
| 1 | concept ⟺ pub type | "spec concept is a pub type" | **graph-specs L1** (live) | — |
| 2 | literal presence/absence, file-scoped | dream_listener no-XADD; podman ban | **cfdb `:Literal`** (live) | — (2 greps should be promoted NOW) |
| 3 | callee-name + caller-qname scope | `.unwrap()` in prod | **cfdb `:CallSite`+`INVOKES_AT`** (live) | — |
| 4 | pub fn ⟺ spec citation (the X-ray) | `compose_meta_verdict` uncited | **graph-specs, B2 verb-anchoring** (additive `pub fn` collection + `- verb:` bullet) | small graph-specs feature; opt-in per spec |
| 5 | match-arm emits variant | RoleStarted-emit | **NOTHING clean** (grep stands) | a cfdb control-flow/`:Emit` node — beyond B1 call edges |
| 6 | receiver-typed data-flow | reaper dedicated conn | **NOTHING** (2 greps) | **B1 cfdb-hir `:CallSite + CALLS`** (receiver type) OR agentry-owned newtype (orphan-rule cascade) |
| 7 | fn-signature shape (async-ness) | synthesize_meta_brief non-async | **NOTHING** (`:Item` has no `is_async`) | cfdb `:Item.is_async` attr OR **solid tier-3 type alias** (cheap, preferred) |
| 8 | rule ⟺ owning-spec back-link | "every cypher cites its `INV-<ctx>-*`" | **cfdb/grep over header text** (ddd's design) | none new — referential-integrity check, not a parser |

Empirical corrections vs prior rounds: `:Concept` is NOT a usable spec source in agentry (row 4 is
graph-specs only); `:Item` has no async attribute (row 7 confirmed); the dream_listener greps are
row-2 (cfdb-today), not B-debt.

---

## 5. Bottom line

- **Fork: graph-specs wins, decisively and empirically.** cfdb's `:Concept`/`CANONICAL_FOR` is a
  TOML-sourced overlay (`.cfdb/concepts/*.toml`), is a Phase-A stub at the pinned rev, has **zero
  nodes in agentry's actual keyspace** (`MATCH (c:Concept)` → UnknownLabel), and cfdb's only
  doc-scanner (`enrich-rfc-docs`) excludes `specs/` by design. The spec-citation set can only come
  from graph-specs's spec reader. Routing the X-ray through cfdb manufactures the very second concept
  source CLAUDE.md forbids. The draft's §4 already places it correctly; I ratify the draft over
  clean-arch on this point.
- **Top draft defect:** §5.3/§8 over-promise that B1+B2 zero the greps. Reality (verified):
  2 greps are cfdb-today (promote now), 1 needs control-flow modeling beyond B1, 1 is best killed by a
  type (solid tier-3), only 2 are true B1. And the `.cfdb/graph-specs.rev` lockstep hazard is
  unaddressed — verb-anchoring must be **opt-in per spec** to keep the rev bump non-breaking.
- **Missing precursor:** daemon.rs decomposition (ddd §4.4) must precede the verb harvest or the
  per-crate X-ray number is a meaningless lump across 6 contexts.
- **Second-parser risks:** clean-arch's cfdb-`:Concept` route (dissent, resolved); solid's bash
  verb-tier for the 2 cfdb-expressible greps (partial dissent — send those to `.cypher`). ddd's
  anchor-ledger and solid's transitional-header discipline: both endorsed, neither adds a parser.

— rust-systems lens, R2
