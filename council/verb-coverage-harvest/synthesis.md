# Council synthesis — Verb-coverage harvest RFC

Convened: 2026-05-22. Lenses: ddd, clean-arch, solid, rust-systems (4-lens,
per RFC-034 minimum; the tooling/anti-drift focus matched the
`council/target_repo/` precedent of ddd + clean-arch + cfdb + graph-specs).

Protocol: **anchoring-free**. Each lens ran an independent deep-dive (r1)
against `develop` — where the draft RFC does not exist on disk — and only then
read the draft + peers for adversarial critique (r2). The operator's mandate:
hunt vertical/horizontal split-brain, concept duplication, unabstracted parallel
implementations; rule on dogfooding-as-first-class.

## Verdict

**RATIFY WITH REVISIONS.** The draft's diagnosis (graph-specs is a noun-vaccine;
verb-heavy crates drift; the harvest methodology exists but stalled) is sound and
independently re-derived by all four lenses. Three structural defects in the
draft's *mechanism* must be fixed before the RFC is actionable. None of the four
lenses dissents from the program; the dissents were about *how*, and all were
resolved in deliberation.

## The contested fork — RESOLVED: the X-ray lives in graph-specs

clean-arch r1 placed the drift X-ray in cfdb ("cfdb already holds both halves —
`:Item{kind:fn}` + `:Concept` + `CANONICAL_FOR`"). rust-systems dissented.
Resolved empirically against the pinned `cfdb 0.4.1` (rev `0d97e1b`):

- `cfdb enrich-concepts --help`: `:Concept` is materialized from
  `.cfdb/concepts/<name>.toml`, **not** `specs/concepts/*.md` — cfdb's own TOML
  overlay, a *second* concept source.
- agentry has no `.cfdb/concepts/` dir; `MATCH (c:Concept)` against the committed
  db-local returns `UnknownLabel "did you mean Context?"` — **zero** concept nodes.
- `enrich-concepts` is a Phase-A stub at the pinned rev.
- cfdb's only markdown scanner, `enrich-rfc-docs`, scans `docs/**` + `.concept-graph/*.md`
  and **excludes `specs/` by design.**

**The spec-citation set can only come from graph-specs's spec reader.** Routing
the X-ray through cfdb would manufacture the second concept source CLAUDE.md
forbids. clean-arch **concedes** (its r2 verified the same facts). The paired-tool
division survives, now correctly co-located: **graph-specs** holds spec verbs +
computes `code_fns − cited_verbs` (measurement) and owns verb-anchoring
(prevention); **cfdb** supplies the code-fact fn list and owns the disjoint
receiver-typed data-flow track. Non-negotiable: no bash re-parse of `specs/` in
`arch-check.sh`, no `.cfdb/concepts` shadow source, no standalone X-ray tool.

## Unanimous convergences (independently re-derived)

### 1. The locus mechanism — kill the tier enum, adopt a back-linked contract

All four lenses independently rejected the draft §3 enforcement-tier *tag/enum*.
solid: leaky enum (OCP — values are tool names that churn; SDP-inversion — the
spec depends on the tool taxonomy; ISP leak). ddd: it is a *4th encoding* that
enforces the tag's *presence* but not its *truth* (a `[tier:cfdb]` bullet whose
cypher was never written passes CI). The tree already prefers the locus form —
`dreaming.md:157` writes "Fence: arch-check — composer is non-async fn", and
only 6 of 14 cypher rules currently cite an owning spec (broken traceability).

**Converged contract (one mechanism, no central registry):**

- **Canonical record** = one bullet under the **owning** spec's
  `## Operational invariants`, carrying `INV-<context>-<anchor>` (the prefix *is*
  the ownership claim — mechanical, greppable).
- **`enforced-by:`** — pointer to exactly one fence artifact: a `.cypher` file, a
  fence file, a type-level guarantee, or a `prose-only: <why>` waiver.
- **`retire-when:`** — a predicate naming the tool-feature or type-change that
  converts or deletes this fence (solid). This is the forcing function (see §below).
- Every fence **back-links** its one `INV-<context>-<anchor>` in its header.
- **Tier is *derived* by reading the `enforced-by:` pointer's location — never
  stored on the invariant.** The §4 histogram is computed, so it cannot lie.
- **One bidirectional CI referential-integrity meta-check** (zero-tolerance,
  cfdb-style negative rule, grep over header text — no new parser): forward =
  every INV is cited by a real fence OR carries a `prose-only:` waiver; backward =
  every fence cites a real INV. "fenced vs prose-only" becomes *computed*.

### 2. Tier-0 structural — make illegal states unrepresentable (draft omits it)

solid: add a tier strictly preferred above every external fence — **"if an
invariant can be made a type-level impossibility, a fence for it is a code
smell."** Verified split of the 6 `arch-check.sh` greps (solid × rust-systems
reconciled against `cfdb schema-describe`):

| grep (arch-check.sh) | best retirement | tier |
|---|---|---|
| synthesize_meta_brief non-async | pure `fn(..) -> Brief` signature that cannot name `ConnectionManager` (`:Item` has no `is_async` attr anyway) | **Tier-0 structural** |
| reaper dedicated-conn | `DedicatedConn` newtype | Tier-0 structural — **caveat:** foreign-type (`ConnectionManager`) newtype hits the orphan rule + caller cascade (rust-systems); fallback is B1 cfdb receiver-type |
| projector dedicated-conn | same `DedicatedConn` newtype | same |
| dream_listener no-XADD on briefs | capability-narrowed constructor never handed the briefs-stream writer | Tier-0 ideal; **cfdb `:Literal` today** as interim (rust-systems) |
| dream_listener emits onto triggers | control-flow *presence* property — survives; `:Literal` reach TBD by implementer | residual CI fence |
| lifecycle emits RoleStarted | control-flow presence; needs modeling beyond B1 call-edges | residual CI fence (grep until then) |

So **3–4 of 6 greps retire structurally or to cypher *now*** — only ~2 are true
B1 (receiver-typed data-flow), and only ~2 are genuine long-lived CI fences.
rust-systems warning: every Tier-0 `pub type` auto-enrolls in graph-specs L1
(same-PR spec edit required).

### 3. The forcing function — DRAIN, do not TAG (the draft's worst defect)

The draft §5.2/§7 makes each grep **legal forever** if it carries `[tier:grep]` +
an open `b-migration` issue. solid: that is half-A *with a paper trail* — "humans
doing what the binary should do" (`08-paired-tools.md:41`, the explicitly-wrong
shape). **Fix:** the forcing function is the machine-checkable **`retire-when:`
predicate**, tripped in CI by the tool-capability's *arrival itself* — not a human
closing an issue. The 6 greps are drained into first-class self-describing fence
files with the cypher rules' header discipline, looped by the existing runner.
B's definition-of-done stays `grep + prose = 0`, but it is now enforced by
predicates, not promised by issues.

### 4. Vertical slicing — the corpus-wide fence is the horizontal burger

clean-arch: draft §9 step 3 ("one PR — all grep/prose invariants get tags +
issues") tags 10 specs corpus-wide before any one context is fenced =
enforcement theater + a stated-vs-enforced split-brain across 36 half-fenced
specs. **Corrected:** the forcing function arrives **per-slice**. First vertical
slice = one context, end-to-end (anchors + fences + meta-check scoped to it, where
deleting an invariant fails CI); each later context adopts by precedent; the
meta-check widens as contexts are claimed; the global mandatory gate flips only
after the last context. Same teeth, sliced vertically.

### 5. No `daemon.md` — glue is not a context (the §7 priority-1 error)

ddd + clean-arch + rust-systems: `daemon.rs` (2,643 LOC, 0 pub type, 31 verb-fns)
is a composition root spanning ≥6 contexts. Authoring `daemon.md` would CREATE a
context that duplicates six specs' concepts — fails the spec-first CREATE bar.
**Reattribute** each daemon invariant to its owning spec (ddd's map):

- `dol_*` / `on_all_children` / `compose_meta_verdict` → `dreaming.md`
- `finalize_shipped_team` / `compose_verdict` → `outcome.md`
- `await_fsm_settled` / `resolve_rework_target` / reaper+projector greps →
  `brief_lifecycle.md` + `brief_state_stream.md`
- `mint_permit` → `permits.md`; `resolve_repo` / `fetch_profile` →
  `repo_materialization.md` / `profile.md`

**Precursor (ddd + rust-systems):** the verb X-ray partitions **by bounded
context, not flat per-crate** — otherwise `daemon.rs`'s coverage number is a
meaningless lump. `daemon.rs` should be decomposed into context-conformist modules
as the harvest reaches each context.

**First slice = `brief_lifecycle.md`** (both ddd and clean-arch chose it
independently): it already carries ~11 fully-authored *unfenced* prose invariants
(`:392-521`), is a real H1-owned context, and owns 4 of the 6 greps. **Zero new
spec.**

### 6. Dogfooding is first-class AND acyclic — but state WHY

All lenses: dogfooding is first-class, and the loop is **acyclic** because fences
are static analyzers over *source text*, run by pinned external binaries
(`arch.yml:80-88`), never importing/executing `orchestrator-runtime` — "the X-ray
works on a corpse, so a broken daemon cannot corrupt its own verdict." The RFC
must state the three rules verbatim (ddd + solid converged):

1. **Judging stays in CI, never the daemon** (author ≠ judge at the fleet level).
2. **Fences are CI-time on a fresh extract — never consulted from the daemon's
   stale `#620` intake cache.**
3. **Ratification is owned by a context OUTSIDE the dreaming loop (human/council);
   fleet-authored fences land INERT** (modelled like spec `status: draft` — they do
   not count toward the bijection or block any brief) until ratified. Otherwise the
   control loop becomes a tautology — the system redefines the concepts it is
   judged against.

Plus the **homonym guard** (ddd): the X-ray *detects* cross-context name
collisions and escalates to council — it **never** auto-resolves/unifies them.
Reference case: the deliberate `Verdict` / `VerdictKind` / `EventVerdict` /
`Outcome` / `AgentOutcome` / `RunOutcome` separation across 4 specs
(`outcome.md` H1 declares it). A name appearing N× is a council question, not a
coverage gap.

### 7. Cross-dogfood hygiene (rust-systems)

Verb-anchoring is **additive** to graph-specs (its Rust reader already walks the
AST and ignores `fn`; have it also collect `pub fn` + parse one `- verb:` bullet
with the same reader). Make `- verb:` **opt-in per spec** (a verb-less spec stays
L1-only), so the `.cfdb/graph-specs.rev` bump is non-breaking and verbs land
spec-by-spec, one PR each — mirroring the one-cypher-rule-per-PR discipline. Lock
cross-facts as bytes-on-disk (`cross-locked.json`), not a SHA-pin + cron.

## Action items — RFC deltas

1. §3: replace the tier enum with the `INV-<context>-<anchor>` + `enforced-by:` +
   `retire-when:` back-linked contract + the bidirectional bijection meta-check.
2. New §3.0: Tier-0 structural (unrepresentable) as strictly preferred; the
   6-grep retirement table.
3. §4: X-ray in graph-specs (confirmed); partition by bounded context; histogram
   derived; homonym detection → council escalation.
4. §5: forcing function = `retire-when:` predicates + DRAIN the 6 greps into
   first-class fence files; no "tag + open issue forever".
5. §6: the three acyclic-dogfood rules + inert-until-ratified, verbatim.
6. §7: delete `daemon.md`; reattribute via ddd's map; X-ray-by-context precursor;
   first slice = `brief_lifecycle.md`.
7. §8: corrected B1/B2 grep split (2 cfdb-`:Literal` now, ~2 structural, ~2
   residual fence); B1 = receiver-type for reaper/projector only; `- verb:` opt-in.
8. §9: per-slice forcing function, not corpus-wide; first slice end-to-end.

## Residual dissents (recorded, minor)

- solid would formalize a bash verb-tier for the 2 cfdb-expressible greps;
  rust-systems sends those to `.cypher` instead (no bash dead-end). **Resolved in
  rust-systems's favor** — cfdb `:Literal` is available today; do not formalize a
  bash tier that B immediately retires.
- exact `:Literal` reach for the `triggers-emit` grep is implementer-verifiable;
  flagged, not blocking.
