# Reconciler design-council — synthesis (resolves the dry-run contradictions)

Third council on the reconciler. The implementation dry-run (6 coder
sub-agents) found the council-ratified draft was architecturally sound
but NOT implementation-ready: ~6 design contradictions + factual
mis-citations. Operator ruled the design findings are the council's to
resolve. Mechanism: `TeamCreate` team `reconciler-design-council` (§2b),
5 lenses, RESOLUTION mandate (decide, not critique).

## Decisions

### D1 — SubstrateProbe surface
- **Return `Result<bool, SubstrateProbeError>`** — keep `bool`. The
  "bool can't feed the kill loop" contradiction was a FALSE premise:
  `kill_containers` targets by `brief_id` label, not probe-returned
  names. The inline `podman ps` is an adapter SRP-leak; the kill effect
  uses `podman kill --all --filter label=agentry.brief={id}` (no names).
- **Error type `SubstrateProbeError`**, NOT `ProbeError` — genuine
  homonym with `auth_probe.rs:71 ProbeError` (substrate-auth, different
  context). [ddd; cleanarch/solid had kept `ProbeError` without seeing
  the collision — ddd's evidence decides.]
- **Lives in `reconciler_ports.rs`** (orchestrator-runtime,
  reconciler-facing), not infra/executor. Sibling read-port to the #722
  `Executor` (which has no read method).
- **Consolidate** the existing private
  `daemon_resume.rs::container_alive(agent_id:&str)->bool` onto
  `SubstrateProbe` (avoid a third liveness probe / split-brain) — but as
  a CAREFUL migration: it changes boot-classification from
  infallible-bool to `Result`. Flag as a build concern, possibly its own
  slice.

### D2 — cursor convention + raw writers 5 & 6
- **`advance_state` (live brief):** adapter `conn.get`s the existing
  persisted cursor and threads it back unchanged. No new port method, no
  Lua KEYS-arity carve-out (the single `LUA_PROJECTOR_WRITE` is
  load-bearing for atomicity). [cleanarch]
- **Migrate writers 5 (`daemon_resume::mark_failed`) & 6
  (`intake_validation::emit_intake_reject`) through `StateProjector` in
  ALPHA** — a net SAFETY GAIN: today's raw `conn.set` bypasses
  `TERMINAL_GUARD`, so a boot-resume `Failed` can clobber a `Shipped`.
  Pass the `"0-0"` genesis sentinel where no live cursor exists. [safety]
- **Empirical basis (safety, decisive):** the `:state_projector_cursor`
  key is WRITE-ONLY and `RedisEventSource::resume_from` has ZERO
  production callers — the "resumed projector reads the cursor to replay"
  path is unwired dead scaffolding; the reaper already writes a synthetic
  cursor today (`reaper_redis.rs:460`). So no live replay to corrupt.
- **Spec clarification:** "MUST NOT fabricate a trace id" = MUST NOT
  invent a FORWARD cursor that advances replay position; the `"0-0"`
  genesis sentinel (asserting "nothing consumed") is permitted for
  writers with no trace stream. (If `resume_from` is ever wired,
  preserve writer-5's cursor via GET — deferred; dead today.)

### D3 — NoState outcome + ReconcilerSink surface
- **Add `Purged` to `ReconcileOutcome`** (payload-less marker):
  `Healthy | Terminated { reason: Reason } | Advanced { to: BriefState }
  | Skipped { cause: SkipCause } | Purged`. [ddd+solid+safety; rust
  conceded]
- **`Purged` dispatches ONLY to the single existing
  `ReconcilerSink::delete_orphan_keys`** (`reaper_ports.rs:209/:517`),
  NEVER `terminate_orphan`. One DEL effect, one outcome label — no
  split-brain (rust's concern, resolved). `Terminated` is wrong (writes a
  `:state` tombstone → moves the leak + double-handles a live intake at
  version-0/CAS-bypass); `Skipped` is wrong (no-op → permit leak →
  reopens #1298). `Purged` is the only correct outcome. [safety]
- **Restore `delete_orphan_keys` to the `ReconcilerSink` trait** (the
  spec sketch dropped it — a real surface loss). `push_event` is
  adapter-internal per ddd — verify trait-vs-adapter status against
  `reaper_ports.rs` at build (non-blocking).
- NoState threshold stays the safety knob (generous, bounded above max
  intake→first-`:state` latency; source const).

### D4 — crate home
- **`ReconcileAxis`, `ReconcileOutcome`, `SkipCause`, `SubstrateProbe`,
  `SubstrateProbeError`, `ReconcilerSink` → `orchestrator-runtime`**
  (`reconciler_ports.rs`). Decisive: the port traits are
  `#[async_trait]`; `orchestrator-types` is pure-types with NO
  async-trait dep (rust). The enums are transient/not-serialized and
  change for runtime-behavioral reasons, not wire-format (solid CCP); the
  reaper predecessor already lives in runtime.
- **`BriefStateRecord.version: u64` field → `orchestrator-types`**
  (where `BriefStateRecord` lives; it IS wire-serialized), with
  `#[serde(default)]`.
- cleanarch's "pure vocabulary → types" was OVERRIDDEN: the precedent it
  cited (`BriefState`/`Reason`/`Decide` in types) holds because those are
  serialized / published-language (consumed by role-runtimes); the
  reconciler enums are transient daemon-internal vocabulary. Split by the
  serialization boundary.

### D5 — `Skipped { cause }` typing
- **`pub enum SkipCause { VerdictEmitted, OperatorGated, NotMyNodeClass }`
  with its own `## SkipCause` H2.** Not `&'static str` (open
  discriminator, violates closed-match doctrine), not nested non-pub
  (graph-specs bijection). [rust]

### D6 — CAS mechanics
- **(a) Increment Rust-side; Lua compares-and-SETs-verbatim.** Caller
  sets `record.version = existing_version + 1`; the Lua branch reads
  `existing.version`, compares to the passed `expected_version`, rejects
  on mismatch, and on match `SET KEYS[2] ARGV[1]` VERBATIM (no
  decode-mutate-encode). The lost-update guard is the atomic compare
  inside the EVALSHA (Redis single-thread serializes B's GET after A's
  SET → B sees `existing.version` already incremented → rejected), NOT
  the increment site. Verbatim SET is REQUIRED to avoid cjson
  round-trip corruption (field reorder/drop). [rust proposed, safety
  confirmed + withdrew "increment in Lua"]
- **(b) Add a separate `StateProjector::write_cas(record, last_trace_id,
  expected_version) -> Result<(), StateProjectorError>`** with a default
  impl so the ~9 existing doubles compile unchanged; production
  `RedisStateProjector` overrides. Do NOT add `expected_version` to
  `write` (breaks 9 doubles + ISP — projector callers have no CAS
  semantics); do NOT carry it on `BriefStateRecord` (conflates persisted
  value vs CAS expectation). `ReconcilerSink::advance_state` delegates to
  `write_cas`. [rust+solid] Build note: the default must not let a double
  silently no-op a CAS it is tested against — the real adapter needs a
  contract test (§6).
- **(c) `VersionGuardRejected` at the 4 wildcard match sites MUST be
  explicitly handled — and MUST NEVER be daemon-fatal.** The spec's
  earlier "compile-break is the forcing function" claim is FALSE: all 4
  sites (`lifecycle_driver.rs:262/461/576`, `reaper_redis.rs:460`) have
  `Err(e) =>` wildcards, so the variant compiles clean and is silently
  miscategorized. **`lifecycle_driver.rs:576` currently maps it to FATAL
  `Error::Config` → aborts a live brief under writer contention →
  reopens #1298.** Required handling: terminal sites (262/576,
  reaper_redis:460) log the expected race (INFO) and continue; the
  non-terminal projector site (461) logs (WARN in alpha — no concurrent
  non-terminal writer until FsmAdvancement lands; INFO after) and
  continues — NEVER `Error::Config`. The brief must enumerate all 4 as
  UPDATE verbs; it cannot rely on the compiler. [safety must-fix +
  rust per-site]

## Factual corrections (not deliberated — author applies)
- `walk_topology` belongs under **`brief_lifecycle.md ## BriefInventory`**
  (the owner; `brief_state_stream.md` has zero `BriefInventory`), NOT
  `brief_state_stream.md` as my prior amendment mis-cited.
- `desired_next` inverts **`advance_walker` (lifecycle.rs:749)**, NOT the
  nonexistent `compute_ready`/`inbound_satisfied`/`read_walking_view`.
- The Build-obligations "compile-break forcing function" text is wrong
  (see D6c) — replaced with the explicit 4-site enumeration + non-fatal
  mandate.

## Mitigant (de-risks incremental build)
Draft-suppression (shipped, #1351) means `reconciler.md` sits as
`status: draft` requiring NONE of its types until the final slice removes
the status — so the graph-specs bijection pressure (which several
dry-run agents flagged) is deferred to un-drafting; incremental slices
are viable.

## Verdict
All six design decisions resolved; two contested points (D3, D6a) closed
by concession. The draft is updated to this decision set. The reconciler
build remains roadmap-deferred; the slicing (prereq CAS types → rename →
advance_state, keep `REAPER_AGENT_ID` value untouched) is brief-authoring
sequencing, not spec design.
