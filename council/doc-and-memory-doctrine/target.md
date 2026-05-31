# Council target — Documentation & Memory Doctrine (round 1 framing)

> Lens-neutral framing for all lenses. **Lens isolation rule: do NOT
> read another lens's verdict during your run.** Synthesis happens after
> all lenses return. Produce your verdict in the 3-section format (§
> Output contract) and a per-proposition verdict.

## What is being decided

A doctrine for how agentry organises **documentation and memory** so the
fleet (and OSS humans) can know what the system does, across **many
parallel projects**, without accreting prunable cruft.

Read, in order:
1. `docs/rfc/RFC-doc-and-memory-doctrine.md` — the propositions P1–P7,
   the verifiability gate, the open questions. **This is what you vote on.**
2. `docs/2026-05-31-doc-and-memory-doctrine.md` — the full model (two
   planes, authority axis, chinese walls, tenant #0, consistency gate).
3. `docs/2026-05-28-memory-architecture.md` — the authority axis L1–L6
   and the disaster shape (authoritative+opaque+opinion).
4. For your lens, the cited specs: `specs/concepts/lessons.md`,
   `specs/concepts/dreaming.md`, `specs/concepts/anchor_resolver.md`,
   and `docs/architectural-control-loop.md` (the process + verifiability gate).

## Archaeology (current state, file:line where it matters)

- The repo already practices a `council → RFC → spec` provenance web;
  RFCs cite `council/<feature>/synthesis.md`. P6 (ephemeral scaffolding)
  **conflicts** with this — the council must resolve it (open question 1).
- `docs/README.md` is an enforced index ("orphan docs are a recurring
  failure mode"). It mixes human-plane narrative and agent-plane pointers.
- `graph-specs check` enforces Concept-level (noun) equivalence only;
  Signature/Relationship/BoundedContext are dormant
  (`docs/rfc/RFC-verb-coverage-harvest.md`).
- Per-target-repo doctrine ownership is **operator-ratified 2026-05-25**
  (`docs/roadmap/next-next-admiral-captain-hierarchy.md ## Per-target-repo
  doctrine ownership`): each target_repo owns its `specs/concepts`,
  `.cfdb`, lessons, memory. Chinese walls (P4) **hardens** this from
  convention to substrate; do not re-litigate the ownership split itself.
- The `archivist` homonym is live and dangerous: the #611 archivist
  (L5, stores digests) vs the doctrine-archivist (L1, re-derives). Any
  verdict using "archivist" must disambiguate.
- The methodology tier (P7) has no home today: `LessonKind` is a
  7-variant *failure* taxonomy; no scored-method library, no
  method→skill graduation.

## Constraints (operator, binding)

- **Facts, not opinions.** Banning opinions is a determinism + safety
  invariant, not a style preference.
- **Limit the sources at write time.** Derivable → never a file.
- **No baseline / ratchet / allowlist** for any fence proposed.
- **Mechanizable or explicitly prose-only** — per the control-loop
  verifiability gate, every invariant you ratify must be tagged one or
  the other; if mechanizable, name the fence.

## Output contract (your verdict file `council/doc-and-memory-doctrine/<lens>-r1.md`)

1. **Archaeology** — lens-specific findings from reading the inputs
   (file:line). What does the current code/spec/doc surface actually do
   that bears on these propositions?
2. **Per-proposition verdict** — for P1..P7: ACCEPT / ACCEPT-WITH-AMENDMENT
   (state the amendment) / CONTEST (state why). Be specific.
3. **Non-negotiables** — rules your lens insists on, each tagged
   `[mechanizable: <fence>]` or `[prose-only]`. Flag **CONTESTED** any
   item you expect another lens to dispute.

Keep it tight and decision-bearing. Cite file:line. No essays.
