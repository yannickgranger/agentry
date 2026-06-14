# Spec dialect

agentry's spec directory is gated by
[graph-specs-rust](https://agency.lab:3000/yg/graph-specs-rust). This file
describes how the gate reads specs and code; moving a file between
`specs/` and `docs/` changes whether it is under the gate.

## Registry boundary

`specs/` is the spec registry. Only `specs/concepts/*.md` is walked by the
CI gate. Anything else under `specs/` (including this file) is meta and
not parsed.

### Drafts

`specs/drafts/*.md` holds **validated-but-deferred** concept specs —
council-ratified, `status: draft`, `code_landing_pr: null`, NOT yet to be
implemented. They live under `specs/` (versioned, discoverable) but outside
`specs/concepts/`, so the gate does not parse them: a draft's headings
impose no code obligation, and — because the directory itself signals "not
implement me" — a coder reading `specs/concepts/` never sees them. This is
a HARD placement, not the soft `status: draft` front-matter flag the gate
honors silently. Promote a draft by `git mv`-ing it into `specs/concepts/`
in the SAME PR that lands its implementing pub items (flip `status:` and
set `code_landing_pr` then). Implementing a draft while it still lives in
`specs/drafts/` adds pub items with no `specs/concepts/` heading — a
code→spec orphan the gate rejects.

## What the markdown reader parses (in `specs/concepts/`)

- `##` (h2) and `###` (h3) headings — each heading becomes a concept
  node. Heading text is normalised: inline backticks stripped, whitespace
  trimmed, generic parameters removed.
- Fenced code blocks — **none.** Specs carry contracts as **prose with
  titles, never as code.** A ` ```rust ` (or any programming-language) fence
  in a spec pins an implementation — the spec owner coding through the coder
  — which collapses the deliberate spec-ownership ↔ code-ownership tension.
  A trait's contract (its role, each method and what it returns) is expressed
  in prose under the `##` heading; the coder owns the exact signature. The
  gate enforces only concept-level equivalence (heading ⟷ pub item), never
  signature-level equivalence. Non-code fences (` ```text ` diagrams,
  ` ```json ` / ` ```markdown ` data/format examples) are design
  illustrations, not code, and are permitted. Enforced by
  `scripts/arch-check.sh` (the no-code-fences-in-specs fence).
- Bullets prefixed with recognised relationship keywords
  (`- depends on: X`, `- implements: X`) — reserved for relationship-level
  equivalence (future). Parsed but not diffed today.

## What the markdown reader ignores

Prose, paragraphs, ordered lists, tables, bullets without a recognised
prefix, `#` and `####+` headings, links, images, HTML, files outside
`specs/concepts/`, any non-`.md` file.

## What the Rust reader parses (in `crates/`)

Top-level `pub struct`, `pub enum`, `pub trait`, `pub type` declarations
at the root of each `.rs` file. Identifier is the concept name, file path
and line number are the source location.

## What the Rust reader ignores

- Non-`pub` items
- Items gated by `#[cfg(test)]` or `#[cfg(feature = "…test…")]`
- Declarations nested inside `pub mod foo { … }`
- `impl` blocks, `fn`, `const`, `static`, `use`, `macro_rules!`, `mod`
- Tests, benches, examples directories; `target/`, `.git/`, `.claude/`

## The CI gate

One rule today:
1. **Concept-level equivalence.** Every pub type in the code must have a
   heading in `specs/concepts/`; every heading in `specs/concepts/`
   must have a matching pub type. Zero tolerance, no baseline. A trait
   heading maps to its `pub trait` by this rule alone — its contract is
   carried in prose, not a fence.

**Signature-level equivalence is retired.** Specs carry NO code fences
(see "What the markdown reader parses") — a trait's contract is prose, the
coder owns the signature. graph-specs no longer diffs ` ```rust ` fences
(there are none to diff); the no-code-fences-in-specs fence in
`scripts/arch-check.sh` is what keeps them out.

Relationship-level gate is added later — see `.cfdb/README.md`.
_poc_v7: 2026-05-23_
