---
status: draft
code_landing_pr: null
realizes_issue: 1530
note: >
  Pre-authored draft for #1530 (clean-arch: remove reqwest::Client from the
  daemon's pub surface). `## ForgePort` is hard-coupled to a new top-level
  `pub trait ForgePort` — by graph-specs two-way equivalence the heading and
  the type must land in the SAME slice PR. This draft pre-exists the slice
  (drafts/ is gate-ignored per dialect.md ### Drafts); the realizing brief
  promotes `## ForgePort` into specs/concepts/orchestration.md WITH the trait,
  and extends the existing `## DaemonAdapters` prose to name ForgePort among
  the injected trait-objects. Prose-only on purpose: the exact method
  signature (and whether it signals richer than Option per Gate 2) is the
  coder's, reconciled against repo_resolution::fetch_brief_profile.
---

# ForgePort (draft — promote to orchestration.md on landing)

## ForgePort

The forge read port the brief-execution driver depends on, carried as a
trait-object on the `DaemonAdapters` bundle so the daemon library never names
a concrete HTTP transport. Today its one operation is the brief-profile fetch:
given a brief and the loaded `Config`, resolve the brief's `target_repo` and
fetch that repo's `.agentry/profile.toml`, returning the parsed `Profile` (or
the absence signal when the repo declares none / the target is unresolved) —
the operation `repo_resolution::fetch_brief_profile` performs today directly
against a `reqwest::Client`.

`ForgePort` is the missing sibling of the bundle's other injected ports
(`Executor`, `BriefInventory`, `ReaperSink`): each is a trait-object
specifically so the composition root (`bin/orchestratord.rs`) owns adapter
construction and the daemon library stays free of concrete adapter types. The
`forge_client: reqwest::Client` field on `DaemonAdapters` is the one field
that breaks that invariant (`orchestration.md ## DaemonAdapters` —
"the daemon library never names a concrete adapter type"). Lifting the
profile-fetch behind `ForgePort` and injecting `Box<dyn ForgePort + Send +
Sync + 'static>` closes it; the field is moved once at boot, mirroring
`reaper_inventory` / `reaper_sink`.

**Distinct from the concrete transport.** `ForgePort` is the *port* (what the
driver needs); the `reqwest`-backed implementation is the *adapter*, owned by
the composition root and boxed into the bundle. Test doubles substitute a fake
`ForgePort` without touching production wiring — the same substitution property
the other trait-object fields already provide
(`tests/groups/daemon_intake/`). The trait abstracts forge *reads* the driver
needs; it is not the shipper/git-operator forge *write* surface (PR creation,
push), which lives on its own path and is out of scope here.

**Threading.** `setup_brief` (and its `handle_brief` caller) take the
trait-object reference rather than `&reqwest::Client`, so the concrete
transport type disappears from the driver's signatures as well as from the
bundle. This is the Regime-A port-extraction the safe-split council recorded;
landing it before #1218's `handle_brief` decomposition keeps the concrete
client from being threaded deeper into the extracted phase methods.
