# DDD lens — r2: critique of the draft RFC against my r1 finding

> Phase 2. I have now read the draft (`docs/rfc/RFC-verb-coverage-harvest.md`)
> and the clean-arch / solid / rust-systems r1s. READ-ONLY.
> My r1 mechanism: spec h4 invariant = single canonical owner; every fence is a
> typed, back-linked PROJECTION of exactly one `INV-<ctx>-<anchor>`; CI checks
> the bijection; daemon invariants attributed to OWNING specs, never a daemon.md.

## 1. The enforcement-tier tag (draft §3): a 4th encoding that DEEPENS the split-brain

**Verdict: as drafted, the tier tag is a 4th encoding, not the canonical owner I
asked for. It must be subordinated to a locus pointer, or it re-creates the
split-brain at the spec layer.**

The draft §3 makes the *tier* the first-class attribute of an invariant:
`[tier: cfdb]`, `[tier: grep #N]`. But "which tier enforces this invariant" is
**derivable from where the fence lives** — it is a property of the projection,
not of the canonical invariant. Storing it on the invariant means the same fact
("this invariant is enforced by `arch-ban-X.cypher`") is now written in **two
places that must be hand-synced**: the spec's `[tier: cfdb]` tag AND the actual
existence of `arch-ban-X.cypher`. That is precisely the vertical split-brain my
r1 §1 named — and the draft's §5.1 ("tier tags are mandatory, untagged = CI
fail") *enforces the tag's presence but not its truth*. A spec bullet tagged
`[tier: cfdb]` whose cypher rule was never written, or was deleted, passes §5.1.
The tag becomes a claim with no referent — the exact "looks like a fence, fences
nothing" failure (control-loop anti-pattern #2).

This is the same defect solid independently caught ("reject the tier ENUM") and
clean-arch independently caught (`enforced by:` locus bullet, clean-arch-r1:165).
**All three of us converged on the same correction from different lenses.** The
fix is not the tier-as-tag; it is the **locus pointer with a referential-integrity
check**.

Note the draft is already inconsistent with itself here: `dreaming.md:157`
*already* carries the locus form I want — `Fence: arch-check — the composer is a
non-async fn...` — naming the enforcer, not a tier label. The tree already
prefers locus over tier. The RFC should ratify what the corpus already does.

## 2. The converged locus mechanism (reconciling draft / solid / clean-arch / me)

The four positions reconcile cleanly because they are the same mechanism seen
from four lenses. State it precisely:

### 2.1 The canonical invariant lives in exactly one place
Each behavioral invariant is **one bullet in the `## Operational invariants`
section of the spec that OWNS the bounded context** (per spec-first discipline:
the H1 prose names the owner). It carries a **stable anchor** whose prefix is the
owning context, e.g. `INV-dreaming-composer-pure`. The anchor's prefix IS the
ownership statement — mechanical, not prose. This is my r1 §4.1; it is also
clean-arch's "behavior is owned by the context that owns the behavior, not by a
meta-context" (clean-arch-r1:214) and solid's "partitioned by bounded context,
mirroring `specs/concepts/` ownership" (solid-r1:157).

### 2.2 Each fence is a back-linked PROJECTION, not a co-owner
Every enforcer — a `.cfdb/queries/*.cypher` rule, an `arch-check.sh` grep, a
graph-specs verb-anchor, or a type that makes the state unrepresentable — **cites
exactly one `INV-<ctx>-<anchor>` in its header.** The cypher rules already cite a
spec section informally (6 of 14 do); this makes the citation a typed anchor, not
a prose path, and makes it MANDATORY. The fence's *tier* (grep/cfdb/graph-specs/
structural) is then **read off from which directory the fence lives in** — it is
never written on the invariant. solid's "tier contract" (`(name)->result` facade,
solid-r1:117) is exactly this: the runner discovers tier by enumerating fence
files; the invariant never names a tier.

### 2.3 The bijection is the CI referential-integrity check (the teeth)
A new `arch-check.sh` stage (or a cfdb meta-rule once cfdb can read spec anchors)
enforces, zero-tolerance, no baseline:
- **Forward (no orphan invariant):** every `INV-<ctx>-*` bullet either (a) is
  cited by ≥1 fence file that exists, OR (b) carries an explicit
  `status: prose-only — <why neither tool can express it>` waiver. A bullet with
  neither is a CI failure. This is solid's verb-coverage meta-gate (solid-r1:273)
  and replaces the draft's §5.1 "tag mandatory" with "*link* mandatory and
  *resolvable*."
- **Backward (no dangling fence):** every fence file cites an `INV-<ctx>-*` that
  exists in some spec. A cypher rule or grep citing a deleted/renamed anchor is a
  CI failure. This closes the back-direction traceability gap my r1 §1 measured
  (8 of 14 rules cite no spec at all today).

This bijection is the difference between "harvested" and "fenced" being a
**computed, greppable state** versus the draft's current "tagged" being an
*asserted* state. The draft's §4 X-ray then reports the THREE honest buckets —
`fenced` (link resolves), `prose-only` (waived with reason), `orphan` (CI fails) —
instead of the draft's tier histogram which can't tell a true `[tier: cfdb]` from
a lying one.

### 2.4 Where this leaves the draft's "tier" vocabulary
Keep "tier" only as the **read-only output dimension of the X-ray** (how strong is
the strongest fence on this invariant), computed from the fence directory. Delete
it as a *mandatory tag on the invariant*. The invariant carries an anchor + an
optional `prose-only` waiver; nothing else. That single change converts §3 from a
4th encoding into the canonical owner.

## 3. Daemon attribution — §7 priority-1 must NOT author a daemon behavioral spec

The draft §7 priority-1 says: "`/pre-council` → behavioral spec" for
`daemon.rs` + `lifecycle_driver.rs`, treating the daemon as a unit to be specced.
**This is the per-module aggregate error my r1 §2 named.** daemon.rs is unowned
glue spanning ≥6 contexts; a `daemon.md` would co-own concepts six ratified specs
already own → concept duplication that WILL drift. The revision must
**re-attribute each daemon invariant to its OWNING spec**, harvest it THERE, and
leave the daemon as the thin caller the owning specs already describe it as
(`brief_lifecycle.md:26-27`: "agent dispatch and human notification are layered by
the daemon caller").

I verified the owning specs already claim these verbs. Concrete attribution map
for the first slice (each row: a daemon.rs verb/grep → its owning spec, NOT a new
daemon.md):

| daemon.rs verb / current grep fence | Owning context (existing spec) | Evidence the spec already owns it | INV anchor lands in |
|---|---|---|---|
| `dol_on_brief_terminal` (`daemon.rs:2043`), `on_all_children_resolved` (`:2095`), `children_all_shipped` (`:2349`), `compose_meta_verdict` (`:2202/2292`), `agentry:meta_verdict:emitted`, `:children_pending/_verdicts` | **dreaming** | `dreaming.md:82-99` (MetaCaptain dispatcher owns compose+dispatch; `meta_captain_dispatcher::run_meta_captain_dispatcher`), `dreaming.md:147-157` Brief Composition Boundary | `dreaming.md` |
| `finalize_shipped_team` (`daemon.rs:1826`), `compose_verdict_parts` (`:2292`), `downgrade_empty_rework` (`:2327`), XADD `agentry:verdicts` | **outcome** | `outcome.md` H1 "owns the orchestrator's persisted conclusion… `Verdict`… written to `agentry:verdicts`"; "the daemon composes per-role verdicts into a team-level outcome" | `outcome.md` |
| `await_fsm_settled` (`:1023`), `read_walking_view` (`:947`), `resolve_rework_target` (`:2451`), `downstream_subdag` (`:2427`), `inbound_satisfied` (`:2417`), the reaper/projector dedicated-connection greps (`arch-check.sh:50-85`) | **brief_lifecycle** + **brief_state_stream** | `brief_lifecycle.md:392-521` already carries 11 prose invariants (FSM-no-silent-drop, late-event, topology-root, empty-sink, L-1/L-2); `brief_state_stream.md` owns the Redis substrate the reaper/projector connections touch | `brief_lifecycle.md` (FSM/walker) + `brief_state_stream.md` (connection ownership) |
| `RoleStarted`-emit grep (`arch-check.sh:87-103`) | **brief_lifecycle** | `brief_lifecycle.md:509-521` L-2 invariant explicitly governs the entry-event emit | `brief_lifecycle.md` |
| `dream_listener` no-XADD + triggers-emit greps (`arch-check.sh:105-128`), `synthesize_meta_brief` non-async grep (`:130-144`) | **dreaming** | `dreaming.md:147-157` Brief Composition Boundary already names this exact fence ("Fence: arch-check — the composer is a non-async fn") | `dreaming.md` |
| `mint_permit` (`daemon.rs:2464`) | **permits** | `permits.md` owns the capability envelope; the spawner "enforces but does not own" (`spawner.md:31-33`) | `permits.md` |
| `resolve_repo_for_brief` (`:2497`), `fetch_brief_profile` (`:2551`), `forge_url` (`:2634`) | **repo_materialization** + **profile** | both specs exist and own these surfaces | `repo_materialization.md` / `profile.md` |

**Headline:** the first slice is NOT "spec the daemon." It is "harvest
`brief_lifecycle.md`'s 11 already-written prose invariants into anchored fences"
(clean-arch independently picked the same keystone, clean-arch-r1:87-91) — minimal
authoring, maximal coverage, zero new spec. The dol_*/meta-verdict verbs are a
SECOND slice attributed to `dreaming.md`. No `daemon.md` is created in any slice.
Decomposing daemon.rs into per-context modules is a clean-arch/rust-systems call;
my only DDD constraint is the one constant across all slices: **glue is not a
context.**

## 4. HOMONYM GUARD — the draft has NONE, and the X-ray makes it dangerous

The draft §4 X-ray reports "pub fns not cited by any spec" per crate. The moment
that X-ray (or any future verb-anchoring per rust-systems §4a) scans verb/concept
names across specs, it WILL surface the deliberate Verdict/Outcome family as
apparent collisions. I verified the family is **5 names across 4 contexts, all
doctrine-distinct**: `VerdictKind`+`Verdict` (outcome.md), `EventVerdict`
(agent_contract.md), `Outcome` (registry.md), `AgentOutcome`+`RunOutcome`
(spawner.md). `outcome.md`'s H1 ALREADY carries the discipline verbatim:
"Distinct from `agent_contract::EventVerdict`, which is the agent's self-report,
and from `lessons::Lesson`." CLAUDE.md spec-first §3 names this exact pair as
"INVISIBLE to a code-only sweep."

A verb/concept scanner that "helpfully" flags these as a coverage gap or, worse,
proposes unifying them, would COLLAPSE a correct bounded-context boundary. The RFC
MUST state the guard explicitly. Required wording for the RFC (new subsection
under §4):

> **Homonym guard (mandatory).** The verb-coverage X-ray and any verb-anchoring
> check are HOMONYM DETECTORS, never HOMONYM RESOLVERS. When a verb or concept
> name appears in more than one `specs/concepts/*.md` file, the tool MUST treat it
> as a flagged cross-context name collision and emit it for human/council review —
> it MUST NOT (a) report it as a coverage gap, (b) auto-cite one spec's verb to
> another spec's pub fn, or (c) propose unifying the names. A cross-context name
> collision is resolved ONLY by reading the owning specs' H1 prose and "Distinct
> from `<other>`" callouts (per CLAUDE.md spec-first discipline §3) and is a
> **council escalation**, never an automatic action. The deliberate
> `Verdict`/`VerdictKind`/`EventVerdict`/`Outcome`/`AgentOutcome`/`RunOutcome`
> separation across `outcome` / `agent_contract` / `registry` / `spawner` is the
> reference case the tool must NOT collapse.

This complements rust-systems' single-parser rule: the scanner reads via
graph-specs's one parser (rust-systems §5), AND when that one parser sees a name
twice it escalates rather than resolves.

## 5. DOGFOODING — inert-until-ratified is NOT in the draft; here is the exact wording

The draft §6 says contexts are "executed by the fleet, not by the Captain" and §10
says "does not have the Captain author specs… those are dogfooded as briefs." But
the draft NOWHERE states that fleet-authored fences are INERT until a context
outside the dreaming loop ratifies them. This is the tautology hazard from my r1
§6 and is exactly solid's "author ≠ judge" cycle (solid-r1:304-331). Without it,
the dreaming/meta-captain loop could detect drift, author the rule defining drift,
AND have that rule gate its own next brief — the system redefining the concepts it
is judged against.

solid proved the ACYCLIC property holds TODAY (fences are static analyzers over
source bytes, run by pinned external binaries in CI — solid-r1:295-302). The RFC
must make that property a STATED invariant, not an accident. Required wording for
the RFC's dogfooding section (§6 / §10):

> **Inert-until-ratified (mandatory boundary).** The fleet may AUTHOR a fence — a
> brief may write a `.cfdb/queries/*.cypher` rule, an `arch-check.sh` grep, or an
> `## Operational invariants` bullet with its `INV-<ctx>-anchor`. Fleet-authored
> fences land on a feature branch and are INERT until ratified by a context
> OUTSIDE the dreaming/meta-captain loop: the human operator, or a `/pre-council`
> council node. Ratification is modelled exactly like spec `status: draft →
> ratified` (architectural-control-loop.md:216-220) — a draft fence's anchor is
> recorded but does NOT count toward the §2.3 bijection and does NOT block any
> brief until ratified. The JUDGING of drift is performed only by the pinned,
> source-only static analyzers (`graph-specs` + `cfdb` at the `.cfdb/*.rev` pins)
> in CI — never by the live daemon, the FSM, or any brief-time role. Authoring is
> dogfooded; judging is not. The fence definitions and the fence runner MUST NOT
> import, link, or execute `orchestrator-runtime`: a corrupt daemon must never be
> able to alter a verdict (solid-r1:295-302). Dreaming MAY propose
> drift-resorption briefs (it is a published-language consumer of the spec/cfdb
> contract, mirroring the ratified `brief_lifecycle → dreaming` Context Mapping at
> `brief_lifecycle.md:523-539`), but the loop that DEFINES what counts as drift is
> closed only by ratification outside the loop. Otherwise the control loop becomes
> a tautology.

## 6. Where I AGREE with the draft (so synthesis is not all critique)

- §0 framing (drift ⟺ verb-heaviness, graph-specs is a "noun vaccine") is correct
  and matches my r1 verification. The daemon's 0-pub-type invisibility is real.
- §1's diagnosis that the `Fence-rule roadmap` is a tracker with no forcing
  function is exactly my r1 "harvested then orphaned" asymmetry (10 specs have
  invariants, only spawner has a roadmap; brief_lifecycle has the most invariants
  and no roadmap).
- §10's "no second spec parser, no baseline, no Captain-authored specs" is right
  and aligns with rust-systems' single-parser non-negotiable.
- The §5 "forcing function" instinct is correct; it just needs to force the
  *resolvable link* (§2.3 bijection), not the *tag's presence* (§5.1 as drafted).

## 7. Three changes the RFC needs (DDD non-negotiables)

1. **Replace the tier-tag (§3) with the anchored-locus + bijection mechanism
   (§2.1–2.4 above).** The invariant carries `INV-<ctx>-anchor` + optional
   `prose-only` waiver; the fence cites the anchor; CI checks the bijection both
   directions. Tier becomes X-ray output, not an invariant attribute.
2. **Rewrite §7 priority-1 to attribute daemon invariants to owning specs
   (§3 map above); create NO daemon.md.** First slice = harvest
   `brief_lifecycle.md`'s 11 existing prose invariants; dol_*/meta-verdict →
   `dreaming.md`; finalize_shipped → `outcome.md`.
3. **Add the §4 homonym guard and the §6 inert-until-ratified boundary verbatim
   (§4 and §5 above).** Neither is in the draft; both are load-bearing for keeping
   the bounded contexts intact and the control loop acyclic.
