---
status: draft
code_landing_pr: null
council: RFC-legacy-salvation §12 — ratified RATIFY-WITH-AMENDMENTS (3-lens agent-team, unanimous, 2026-06-20)
rfc: docs/rfc/RFC-legacy-salvation.md
---

<!--
DRAFT — gate-ignored (specs/dialect.md ### Drafts). This is the pre-slice spec text the
RFC's slices promote into the enforced layer WITH their backing pub types. Settled:
the bounded context + the RATIFY-WITH-AMENDMENTS council statute (RFC §12). OPEN premises
are marked **(OPEN — operator)** or **(OPEN — depends)** in place and MUST be resolved
before the slice that realizes the concept lands — never assumed from analogy
(feedback_self_confirming_assumption).

Bounded-context split (RFC §6, §12-Q6): the salvage **machinery** below is an
agentry-self capability (promotes into agentry's specs/concepts/). The **content** it
produces — a specific client's CanonicalDomainModel — lives in that client repo's own
specs/concepts/ (keyspace per client), never here.
-->

# Legacy Salvation

The bounded context that owns *reconstructing a lost-or-corrupted business domain from its
residue, controlling it, and converging the stack toward a canonical truth*. It is a
capability agentry runs **against a client target** (e.g. qbot-core); the client owns its
domain, agentry owns the salvage machinery (`feedback_agentry_is_runner_not_composer`).

It is a **legacy workflow**, distinct from greenfield in one decisive way: the canonical
specs are **instrumental, not the destination** — the destination is a controlled, then
cleaned, codebase. The loop, per bounded context, is **find canonical → construct →
cleanup**: reconstruct + adjudicate the truth, land the **fences** on the characterized
findings (control the beast) plus the canonical record, then converge the code.

**Distinct from greenfield reconciliation (the crux).** agentry's normal rule — "code is
ground truth, the spec reconciles to it" — does NOT hold on a corrupted domain: the code
contradicts *itself* (a split-brain is two code sites each claiming the truth). Salvation
reconstructs a **third reference**, the `CanonicalDomainModel`, against which BOTH the code
and the stale docs are measured; for the duration of a slice the spec is the target and the
code is the debtor. Normal two-way reconciliation resumes once a context is salvaged.

## CanonicalDomainModel

The reconstructed, adjudicated desired state of a client's business domain: the set of
bounded contexts, concepts, and invariants the stack *should* hold. Each concept has
**exactly one owning context** — an invariant the salvage process **achieves** by
adjudication, never assumes (an orphan's owning context is *assigned* against the
reconstructed context map, not recovered from the lost original). Authored as **prose
contracts** (no code fences) and realized in the **client repo's own** specs/concepts/
(graph-specs-enforced there), never in agentry's tree — this concept is the machinery's
*shape* for "what a reconstructed domain is"; its instances are the client's.

Per concept the model carries a **confidence** (`canonical-confirmed` |
`canonical-provisional`) and a **provenance** (the evidence anchors it was adjudicated
from), and a **verdict**: **RESTORE** (the recovered original intent is correct) or
**REDESIGN** (the legacy is wrong or outgrown — a forward design: a changed concept, a
re-done RFC, an architecture change). The model is built **incrementally and stays
revisable**: a later context can re-open an earlier decision. A REDESIGN verdict routes
through the design cascade (council if substantive, RFC if architecture-level), bound by
the ask-don't-assume discipline, before it rejoins construct → cleanup.

## DiscrepancyLedger

The N-way, multi-source divergence record at the heart of *find canonical* — the
generalization of the `audit-split-brain` *tool* (code-only, 2-way) to multi-source and
business-semantic. Per candidate concept it collects **all witnesses** — each code site,
each doc, each old RFC, each git-history decision — and assigns a **`DiscrepancyClass`**,
plus a **confidence**, a **provenance** (the witness anchors), and a **blast-radius** rank
(how much downstream depends on the concept) to triage attention.

It is a **re-derivable L1 output, never a store**: a pure function of (residue at a pinned
base-SHA + the adjudication decisions). Only the irreversible human input — the adjudication
verdicts — persists, and it already crystallizes into the `CanonicalDomainModel` (the spec
corpus IS the store); a persisted ledger would be a stale cache the reconciler trusts over
re-observed actual state — the same lost-index failure the salvage exists to cure, one
layer up. The `audit-split-brain` tool is **not subsumed**: it stays the code-only scanner;
this is its multi-source generalization as a concept, and the two coexist.

## DiscrepancyClass

The classification a witness-set resolves to — a **rich value, never a bool**: **converged**
(all witnesses agree → canonical-confirmed, cheap), **split-brain** (two code sites disagree
→ adjudicate which is canonical, the other is debt), **drift** (code disagrees with an old
RFC/doc → adjudicate; neither auto-wins), **orphan** (a code rule with zero documented
intent — an implicit assumption; the hard case, attacked by git-archaeology + blast-radius
ranking + must-decide-human), **vestige** (a doc/RFC with no backing code → delete, or
re-implement as canonical). A supporting member of `DiscrepancyLedger`.

## EvidenceAnchor (extends brief_contract `## AssertionAnchor`)

Every witness in the ledger is carried as a **re-runnable premise** — a
`(claim, query, captured_result)` triple over an allowlisted deterministic tool, exactly as
`brief_contract.md #### Grounded-fact accountability` mandates. Salvation **extends** the
existing `AssertionAnchor` union (today cfdb / spec-concept / rg / ra-query) with the
archivist's sources, as additive variants on the closed, exhaustively-matched union:

- a **git-history anchor** — `git log -S<token>`, `git show <sha>`, `git log --follow`,
  re-runnable against the pinned base-SHA: recovers *when and why* a rule entered.
- a **doc / old-RFC anchor** — a file read of the residue.

A finding that cannot be expressed as a re-runnable anchor is an *opinion*, not evidence,
and does not enter the ledger. This is an EXTEND of an existing concept, not a new owner —
it promotes into `brief_contract.md`'s anchor surface, not here.

## SalvageSlice

The per-bounded-context unit of convergence and **the aggregate root of the find →
construct → cleanup cycle**: (1) **find** — assemble the context's `DiscrepancyLedger` and
adjudicate it; (2) **construct** — land the canonical spec + the fences; (3) **cleanup** —
converge the code. Vertical by construction (one context, end to end), prioritized by
**business-criticality × corruption-severity** (the cfdb / audit baseline proposes the
ordering; the operator confirms). *Find* and *construct* and *cleanup* are phases of one
slice, not global stages — adjudication recurs per slice.

Each slice's *cleanup* is realized by **per-brief coder salvage briefs** (the fleet); the
slice does not author code itself (no co-genesis — the canonical pre-exists the brief).

## SalvageFence

The control mechanism, in **two moments** — the split is load-bearing ("control the beast"
≠ "finish the spec"):

- a **containment fence** lands on **characterization** — the instant a finding is classed
  in the ledger ("a split-brain across A/B"; "an undocumented orphan constant"), a cfdb
  fence freezes the corruption: no *new* instances of the pattern. It needs only the
  characterization, NOT the adjudicated canonical, so the beast is controlled immediately,
  while the canonical is still being decided (or redesigned).
- a **convergence fence** lands on the **canonical** — after adjudication, graph-specs
  concept-equivalence + an "exactly one X" cfdb rule bind the code to the canonical.

One rule per PR, zero existing violations (the agentry ban-rule discipline). The
containment-fence catalogue — which characterized-finding patterns get an immediate fence,
and how each retires when its context converges — is **(OPEN — design)**.

## SalvageCrew

The intent-layer crew that runs *find canonical*, declared as topology **data** and
**consumed** through `RFC-topology-reconciler` (this context owns no crew-realization
machinery — re-defining it would be a split-brain at the reconciler seam):

- **harvest** (parallel, read-only): an `archaeologist` over the code; a `doctrine-librarian`
  + a `git-crawler` over docs / old RFCs / git history / research files. The contradiction
  between "what is" (archaeology) and "what was intended" (the archivist) *is* the signal.
- **adjudication** (council only when the domain semantics are genuinely contested):
  a `quant-trader`-class domain expert + a `ddd-specialist` (the owning-context boundary) +
  the **operator** (the oracle for intent the residue underdetermines; the decider on
  must-decide-human orphans). Clear / mechanical discrepancies are Captain-direct.

The crew is a `DeclaredTopology` (roles + headcount + a per-role **lifecycle** field), NOT
the per-brief team `Topology` that carries each salvage brief (the `RFC-topology-reconciler`
§5 homonym). Each instance runs to its lifecycle boundary and exits; headcount is held by
**re-dispatch** (run-to-completion `Batch`), never a kept-alive `Service`.

**(OPEN — operator):** the crew's per-role lifecycle. The find → construct → cleanup
walkthrough *derives* a probable model — harvest roles **per-brief** (a discrete completable
ledger-slice per context, then exit), the campaign orchestrator **context-bounded +
auto-respawn** (it holds the accumulating `CanonicalDomainModel` across many contexts, hands
off at its context limit, #228) — but this is flagged to confirm, never pinned. It became
answerable only by walking the concrete workflow (feedback_self_confirming_assumption).

## The salvage campaign (the domain-salvage reconciler)

The standing loop that drives a target to convergence: it reconciles the
`CanonicalDomainModel` (desired) against the corrupted code (actual) via the
`DiscrepancyLedger` (the diff), converging through **per-brief salvage briefs** (the
actuator). It is the **actuated-control-loop pattern** — the same shape
`RFC-topology-reconciler` instantiates — at the **business-domain altitude**, NOT that
fleet-composition engine; it is this context's own loop, reconciling a domain model rather
than a fleet's headcount. Phase-1 code↔spec convergence further reuses
`reconciliation_loop.md` (coder = actuator, graph-specs = oracle). Progress is the % of the
target's contexts at 0-violations-vs-canonical.

**(OPEN — operator):** the human-in-loop threshold (every find pass, or only on contested /
orphan items — the cheaper default has the crew auto-clear converged + obvious split-brains
and escalate only genuine intent gaps) and the campaign-loop invocation (Captain-invoked via
`orchestration.md ## PendingTopologyApply` now, autonomous-per-fleet later).

## Distinct from

- **`reconciliation_loop.md`** converges *code* toward a *spec namespace* generically
  (coder = actuator, graph-specs = oracle). Salvation REUSES it for *cleanup* but adds the
  find-canonical reconstruction and the multi-source `DiscrepancyLedger` over a *corrupted*
  domain — a campaign, not the generic loop.
- **`RFC-topology-reconciler`** reconciles *fleet composition* (which role-instances run, at
  what headcount + lifecycle). Salvation reconciles a *business-domain model*; same actuated
  pattern, different desired state, different altitude. It CONSUMES that reconciler for its
  crew, never redefines it.
- **`audit-split-brain`** (the tool) detects code-only structural duplication and is not
  retired; `DiscrepancyLedger` (the concept) is its multi-source, business-semantic
  generalization with provenance and adjudication.
