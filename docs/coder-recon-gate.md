# Coder recon gate — read-and-reuse before scaffolding

Design doc. Status: accepted design (2026-06-01); implementation
follow-on. Owner concept: the coder role lifecycle (`spawner` /
`brief_lifecycle`). Sibling to the existing rule "Coders read code;
they do not compile" (CLAUDE.md).

## Problem

Claude coders default to scaffolding new abstractions. Writing fresh
code is cheaper for the model than reading the codebase to find what to
reuse or extend, so the coder creates a parallel type/function/module
rather than wiring into the one that already exists. After enough
briefs the codebase grows N parallel systems doing the same thing.

The system compensated for this by having the **Captain author
prescriptive briefs** — `CREATE | UPDATE | REPLACE <file>:<line>` verbs
that spell out the implementation. That is the Captain dictating the
implementation. It inverts the proper division of labour:

- The Captain should frame **problems** (intent + acceptance criteria).
- The coder should decide the **implementation**, because that is where
  the context lives.

Verb-dictation is a crutch for the coder's reuse-blindness, not a fix
for it. Remove the blindness and the dictation is no longer needed.

## Rejected approaches

- **A discovery/archaeologist role before the coder.** Multiplies roles
  and drifts. A discovery artifact the coder is *gated on consuming*
  turns facts into an implementation plan the coder must follow — the
  Captain's dictation simply relocated into another role. Same
  inversion, more moving parts.
- **A read-only workspace mount, on its own.** Does not physically stop
  compilation: `CARGO_TARGET_DIR=/tmp cargo check` reads RO sources and
  writes artifacts elsewhere, and `cp -a /workspace /tmp/w` defeats it
  outright. The RO mount only bites when the toolchain is also absent —
  and the toolchain is already gone (see the coder image change,
  `INV-allowed_tools-coder-no-compile-path`). So RO mount is not the
  guarantee; it is one half of a two-part fence.
- **A prompt that says "please reuse".** Ungameable structure is
  required, not an instruction the model can rationalise around.

## Proper fix: one coder role, read-before-write, structural

The coder keeps its single role and single brief. Its container
lifecycle splits into two phases:

1. **Recon (workspace `:ro`).** The coder reads — `rg`, file reads,
   `ra-query`/cfdb, `specs/concepts/` — and emits a reuse/extend/create
   decision to a writable scratch path **outside** the read-only
   workspace (e.g. `/recon/decision.md`). REUSE / EXTEND is the default;
   CREATE requires a written justification (synonym searches exhausted,
   no owning concept found). In this phase the coder *physically*
   cannot scaffold (RO workspace) and cannot compile-to-guess (no
   toolchain) — its only path forward is to read what exists.

2. **Write (workspace `:rw`).** Unlocked only after the recon decision
   artifact is present and non-empty (a precondition on the write
   phase). The coder then implements **its own** recon decision.

No new role. The decision of what to reuse/extend/create is made by the
coder, where the context is — not handed down by the Captain. The
read-only first phase is what forces the read; the toolchain absence is
what stops the compiler being used as a search engine. Together they
remove the cheaper-to-scaffold shortcut.

## Consequence: the Captain stops dictating

With the coder doing its own reuse recon, the brief no longer needs
line-level verbs. The Captain authors the **problem**: the intent, the
boundary at stake, and the acceptance criteria. The coder's recon phase
produces the reuse/extend plan; `reviewer-mechanical` gates correctness.
The Captain handles problems and escalations — not implementation.

This is the doctrine-true inverse of the current brief discipline: the
verb grammar exists to constrain a coder that would otherwise scaffold
blindly; once the recon gate constrains it structurally, the verb
grammar is redundant and the brief reverts to a problem statement.

## Incentive alignment

The split aligns each role with what it is actually good at and removes
the failure mode each was drifting into:

- **Captain — defines the objective.** Freed from dictating lines of
  code; authors the problem (intent + acceptance) and handles
  escalations. No longer the implementation bottleneck.
- **Coder — owns the *how*.** Decides the implementation where the
  context lives, but is structurally denied the brute-force shortcut:
  the `:ro` workspace and the missing toolchain mean it cannot scaffold
  or compile-to-guess its way past reading the existing code. Reuse and
  extension become the path of least resistance instead of the path of
  most effort.
- **Reviewer (`reviewer-mechanical`) — the un-gameable arbiter.**
  Remains the sole authority on compilation and correctness, in its own
  toolchain-bearing container, against the proposed diff.

The discipline is enforced by a hard OS state flip (`:ro` → `:rw`), not
by an organizational handoff between roles. The scaffolding bias is
solved at the metal, not by process.

## Enforcement (structural, not prose)

- Recon phase: workspace mounted read-only; scratch decision path
  writable. Enforced by the spawner's mount construction for the coder
  role, not by the role prompt.
- Write phase: gated on the recon decision artifact existing and being
  non-empty (precondition), mirroring the existing `requires_bundle_path`
  precondition mechanism.
- The two-part fence (RO workspace in recon + no toolchain in the image)
  is what makes "read first" the only available move; either half alone
  is bypassable.

## Implementation sketch (follow-on, not part of this proposal)

- Spawner: a two-phase container lifecycle for the coder role — first
  pass with `workspace_mount.readonly = true` + a writable `/recon`
  mount; second pass with `workspace_mount.readonly = false` once the
  recon artifact is observed.
- Lifecycle/precondition: the write phase carries a precondition on the
  recon artifact path.
- Specs: promote this design into `specs/concepts/` (coder lifecycle)
  when the mechanism lands, and revise the CLAUDE.md brief discipline
  from verb-dictation to problem-framing in the same change.
