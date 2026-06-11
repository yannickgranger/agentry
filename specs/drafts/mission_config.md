# Mission scheduler config — the CaptainTick engagement declaration

> Draft (pre-promotion). Realizes the WAKE node of #1728 (B3c activation;
> `specs/concepts/mission.md #### The loop`, `RFC-captain-mission-and-valuation-seam §6`).
> Promotes into `specs/concepts/configuration.md` WITH the types when the
> realizing slice lands (heading hard-coupled per `specs/dialect.md`).
>
> The headings below are the Captain's foreseen surface. The coder owns the
> final shape: promote what is actually built, raise a disagreement-park if
> the real surface diverges rather than forcing these names.

## MissionConfig

Daemon-side configuration for the `CaptainTick` scheduler — the WAKE leg of
the mission loop. Sibling of `DreamingConfig` on `Config`, deliberately NOT a
field on it: forward operational dispatch must not ride the offline/
retrospective dreaming context (`mission.md #### The loop`, WAKE). Carries at
minimum: `enabled` (default **false** — activation is an explicit operator
act, mirroring `DreamingConfig.enabled`), the tick cron spec (serde default,
the `routine_cron` idiom), and the declared engagements list.

#### Invariants

- **Disabled by default.** A fresh deployment never self-ticks; the operator
  flips `enabled` deliberately.
- **The daemon schedules and seeds; it never holds mission state** —
  engagements are scheduling data (which pairs to tick), never objectives,
  progress, or candidate state (those re-derive from `MissionIntent` at wake).

## MissionEngagement

One declared `(captain_instance, target_repo)` pair the scheduler ticks — the
per-pair grain `mission.md #### The loop` WAKE mandates. Each cron occurrence
emits one `Trigger::CaptainTick` envelope per engagement, carrying both fields
(the contract the `meta_captain_dispatcher` CaptainTick arm already consumes:
a missing `captain_instance` is skipped with a warning). Public so peer tests
can construct fixture engagements.
