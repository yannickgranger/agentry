---
status: draft
code_landing_pr: null
council: ratified 2026-06-08 (RFC-officer-circle-and-reconciliation-loop, PR #1665)
rfc: docs/rfc/RFC-officer-circle-and-reconciliation-loop.md
---

# Officer Circle

The bounded context that owns *the spec-authoring fleet*: the standing set of
roles whose only writable artifact is a spec. Where a lone Captain held
solitary authoring authority — and so always found the code slot — the circle
distributes that authority across officers, one per bounded context, with a
commandant as the integration point. Whole-namespace integrity is then a
property of the partition (each concept owned once, each distinct-from an
inter-officer boundary), not one agent's vigilance.

**Distinct from**: the coder fleet (`runner.md`) — officers own the intent
layer, coders own the code layer, and the two meet only through the spec; the
Admiral (`next-next-admiral-captain-hierarchy.md`) — the human's directing
seat, which ratifies and never authors; the dreaming crew (`dreaming.md`) — a
self-improvement context with its own lifecycle, not a spec-authoring role.

## Officer

A spec-authoring role-instance whose charge is exactly one bounded context —
one cohesive cluster of `specs/concepts/`. Its writable surface is that
context's spec alone; its reading surface is the spec namespace, the governing
RFC, and the context map, and never the code tree (code-reading is the
coder's, premise re-execution is the daemon's). Its edges are its context's
edges, so "care only about boundaries" is a property of the role rather than
an instruction to it. In v0 an `Officer` is stateless: one dispatch per
spec-commit, continuity held in Redis; the standing, wake-on-trigger lifecycle
is deferred (RFC C-9, a separate follow-on).

## Commandant

The officer circle's scribe and composition root — the single point at which
per-context officer outputs become one artifact. A `Commandant`'s authority is
integration, not invention: synonym selection and prose consistency among
officer-ratified alternatives. A conflicting design intent on the same surface,
or any design no officer ratified, is the operator's or the circle's, never
the commandant's (RFC C-8).

## Composer

The spec-side identity of the promoted Captain: the role whose sole writable
artifact is a spec, and which carries no verb field and no code-write.
**Distinct from** `captain_cli.md` — that surface dispatches; a `Composer`
authors intent and owns no dispatch operation.

## Partition

The circle's officers tile the spec namespace by cohesive cluster, one officer
per bounded context (the file-per-officer reading is a non-partition: ~44
concept docs across ~7 clusters). `brief_contract.md` is a shared kernel — it
straddles the authoring cluster and the intake cluster, and its
`AssertionAnchor` is consumed by the dreaming context — so it sits under
commandant integration rather than a single officer. The machine carrier for
the context→officer assignment (an `AgentRole` ownership field; an
H1-aware dialect) is itself deferred to its own slice; until it lands, the
partition is doctrine prose, not a gate-enforced guarantee.
