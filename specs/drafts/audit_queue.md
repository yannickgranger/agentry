# Audit queue — drift-audit trigger composition engine

> Draft (pre-promotion). Realizes #909 (`RFC-drift-audit-cadence §4` /
> `§4.2`, Phase-2 trigger composition). Promotes into
> `specs/concepts/captain_cli.md` WITH the types when the realizing
> slice lands (heading hard-coupled per `specs/dialect.md`). The
> sub-command's doctrine prose — three signals, additive composition,
> never-dispatches — already lives gate-green in
> `captain_cli.md` **Audit-queue trigger composition**; this draft
> carries only the pub-type headings the rust reader will demand.
>
> The headings below are the Captain's foreseen surface (peer-tested
> engine types need `pub` — `arch-ban-inline-cfg-test-in-src`). The
> coder owns the final shape: promote what is actually built, raise a
> disagreement-park if the real surface diverges rather than forcing
> these names.

## AuditQueueEntry

One row of the prioritized output list: the bounded-context name, the
set of signals that fired for it, and the `last-audited` date when
`docs/audit/<context>.toml` carries one. A context appears at most
once — multiple firing signals merge into one entry (more signals =
higher priority). Public so peer tests can assert composition results
without shelling out to graph-specs or reading the real
`docs/audit/` ledger.

#### Invariants

- **Never dispatches.** The entry is display/decision data for the
  captain; no brief submission happens from this surface.
- **Signal attribution is complete:** every signal that fired for the
  context is listed, not just the first.

## AuditSignal

Discriminant naming which trigger fired: the X-ray
threshold (signal 1), staleness (signal 2), or on-demand operator
naming (signal 3) — the three signals of `RFC-drift-audit-cadence §4`.
Used in `AuditQueueEntry`'s attribution and in the output rendering.
Additive extension (§4.2): a new trigger adds a variant + its
predicate; existing predicates and the composition loop are untouched.
