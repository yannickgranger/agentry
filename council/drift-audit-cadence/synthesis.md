# Council synthesis — RFC-drift-audit-cadence

Date: 2026-05-23
Lenses: ddd, clean-arch, solid, rust-systems
Rounds: r1 (independent deep-dive) + r2 (adversarial)
Author: captain (Claude)
Precedent: `council/verb-coverage-harvest/synthesis.md`

## 1. Verdict

**4 × RATIFY WITH REVISIONS. Zero REJECTs.**

| Lens | r1 verdict | r2 verdict | Notes |
|---|---|---|---|
| ddd | RATIFY W/ REVISIONS | RATIFY W/ REVISIONS | r2 expanded list 3 → 5 required; cfdb feasibility independently verified (negative). |
| clean-arch | RATIFY W/ REVISIONS | RATIFY W/ REVISIONS | r2 added R4 + R5 from cross-attack; r1 deltas strengthened. |
| solid | RATIFY W/ REVISIONS | RATIFY W/ REVISIONS | r2 self-corrected B2/B3 against own r1 after cross-attack. |
| rust-systems | RATIFY W/ REVISIONS | RATIFY W/ REVISIONS | r2 confirmed every cross-attack target; live find catalogued. |

Council recommends ratification after the §3 deltas are applied.

## 2. Convergent decisions

### 2.1 Unanimous (4/4 lenses, independently)

**C1 — `last-audited:` and operational state OUT of spec doctrine.**
- clean-arch R1 (SDP inversion: fleet writes into doctrine layer)
- DDD R3 (zero precedent in 38 existing H1s; H1 metadata is delivery provenance only)
- SOLID r1 B3 / r2 self-correction (operational config != doctrine)
- rust-systems C (toml dep already in workspace, zero new deps)

**Resolution:** Operational audit state lives in `docs/audit/<context>.toml` (DDD r2 refinement: `docs/audit/` not `.audit/`, to escape the `specs/`-walking CI gate). Threshold N is a `const AUDIT_STALENESS_MONTHS: u32 = 6` in captain Rust source.

**C2 — Owning FILES, not crates.**
- DDD R1 (orchestrator-types is one crate spanning 16 contexts; crate-scoping fires across all 16)
- SOLID R-B / DDD endorsement of file-scope
- clean-arch C (file-scoping preserves composition-root SSOT)
- rust-systems A (cfdb 0.5.0 supports `i.file =~`; precedent `arch-ban-podman-outside-spawner.cypher:126-134`)

**Resolution:** Replace "owning crates" with "owning files" everywhere in RFC §5 and §5.5. Scope predicate uses `i.file =~ '.*<module>\.rs$'`.

**C3 — Two-phase dead detection (cfdb mechanism unbuildable today).**
- rust-systems B1 (5 query patterns tested empirically against extracted keyspace — all fail; cfdb 0.5.0 has no reverse `:CALLED_BY` edge, no sub-query negation, no anti-join)
- SOLID R-A (upgraded to BLOCKING on the RFC: acceptance command is unexecutable)
- DDD R4 (independently verified, evidence in `_evidence/ddd-cfdb-dead-rule-feasibility.txt`)
- clean-arch R4 (interim prescription)

**Resolution:**
- **Phase 1 (TODAY):** `cargo clippy --workspace --all-targets -- -D dead_code` + `cargo machete` as a step *inside* `scripts/arch-check.sh`. No new script, no new tool.
- **Phase 2 (FUTURE):** per-context cypher rule when cfdb gains `:CALLED_BY` reverse edge OR sub-query negation. `retire-when:` predicate points to that capability arriving.
- OCP contract ("zero dead code/concepts/abstractions per context post-pass") is unchanged across phases — only the enforcement mechanism changes.

**C4 — Day-1 trigger state must be explicit.**
- rust-systems B2 (empirically verified: `graph-specs --help` at rev `ecaedb9` shows only `check` subcommand; `report --verb-coverage` does not exist)
- SOLID R-D (RFC §4 implies all 3 signals are operational; misleading)
- DDD R5 ("passive acknowledgement buried in table qualifiers, must be active PRECONDITION callout")
- clean-arch B (trigger composition under X-ray absence; captain god-object risk reassessed but bounded by RFC §4's "captain composes" prose)

**Resolution:** RFC §4 gets a named PRECONDITION section stating day-1 operational state:
- Signal 1 (X-ray threshold) — **DEFERRED** until `graph-specs report --verb-coverage` ships via RFC-verb-coverage-harvest §4 delivery.
- Signal 2 (staleness) — **BOOTSTRAPS** after the first audit-pass writes the first `docs/audit/<context>.toml`.
- Signal 3 (on-demand) — **OPERATIONAL day-1**.

### 2.2 Majority (3/4 lenses)

**C5 — Homonym guard on REMOVE, routed to existing `/pre-council`.**
- DDD R2 (XC-01/02/04 — `Finding`, `Severity`, `DoneGuard` — will hit the first three audit passes on `registry.md`, `review.md`, `agent_contract.md`)
- SOLID R-C r2 (guard-clause on REMOVE, not separate verb; routing distinction preserves SRP)
- clean-arch D (correctly routes to existing `/pre-council`; no second escalation path)
- rust-systems B (no cfdb rule auto-detects homonyms; brief-shape prose required)

**Resolution:** REMOVE verb gets an explicit guard clause: `REMOVE — GUARD: if the item is a confirmed cross-context homonym (XC-class), ESCALATE to /pre-council instead.` Pre-wired before first audit-pass dispatches.

**C6 — `arch-dead-<context>.cypher` naming + dedicated loop.**
- clean-arch R2 (the `*.cypher` glob in `arch-check.sh:26` double-invokes dead rules in both the ban-rules loop and the §5 acceptance command)
- rust-systems D (confirmed verbatim from arch-check.sh; idempotent for outcome but semantically wrong)
- SOLID near-blocking endorsement

**Resolution:** Use `arch-dead-<context>.cypher` naming convention + a dedicated loop in `arch-check.sh` separate from the ban-rules loop. Different failure message ("dead surface" vs. "ban-rule violation").

**C7 — No new crate. EXTEND captain CLI.**
- clean-arch r1 §2 (operator-mediated dispatch suffices; captain dispatch already exists)
- SOLID r1 §2 (EXTEND captain binary with thin `audit` subcommand)
- rust-systems §7 (no new crate, no Cargo.toml deps, no orphan-rule concern)

**Resolution:** RFC §3 CREATE list drops "dedicated audit-orchestration unit". Captain gains a thin `audit-queue` (or similar) subcommand when steady-state cadence begins. Composition root unchanged.

### 2.3 Single-lens findings adopted by silence-no-objection

**C8 — `arch-ban-dangling-inv-anchor.cypher` meta-check conjoint with first PR.**
- clean-arch R3 strengthened in r2 (bidirectionality is single-canonical-form from first use; deferring creates unprotected gap between first anchor and first fence)

**Resolution:** First audit-pass PR lands the dangling-INV-anchor meta-check alongside the first `INV-*` anchor. No deferral.

**C9 — OCP doctrine constraint, predicate-list pattern advisory.**
- clean-arch R5 (doctrine: "signal evaluation must be additive — adding a fourth signal must not require modifying the dispatch loop")
- SOLID B2 r2 self-downgrade to advisory (`captain.rs:40-196` has zero trigger logic today; OCP concern dissolves for THIS RFC)
- DDD E (signal composition is implementation concern; RFC states model not pattern)

**Resolution:** RFC §4 gets the additive-extension doctrine sentence. Predicate-list pattern is mentioned as one valid implementation, not prescribed.

**C10 — Vacuous individual verbs are acceptable.**
- SOLID B1 (reviewer-claude may reject empty REMOVE/ANCHOR)
- DDD D (UPDATE always fires the `last-audited` bump; brief is never fully vacuous)
- SOLID r2 self-acceptance contingent on RFC stating vacuousness explicitly

**Resolution:** RFC §5 states: "Vacuous individual verbs (e.g. `REMOVE: (none found)`, `ANCHOR: (no new invariants)`) are acceptable when the RECONCILE step finds nothing actionable; the UPDATE verb always lands and provides the proof-of-pass artifact."

## 3. Required RFC deltas (consolidated)

Deltas applied in §4. Mapping below for council ratification:

| ID | Section affected | Source | Status |
|---|---|---|---|
| D1 | §3, §6, §8 — `last-audited:` location | C1 unanimous | Required |
| D2 | §3, §6 — threshold N as `const` | C1 + SOLID self-correction | Required |
| D3 | §5, §5.5 — "owning files" not "owning crates" | C2 unanimous | Required |
| D4 | §5, §5.5, §8 — two-phase dead detection | C3 unanimous | Required (BLOCKING) |
| D5 | §4 — day-1 PRECONDITION callout | C4 unanimous | Required (BLOCKING) |
| D6 | §5 — REMOVE guard clause + ESCALATE routing | C5 majority | Required (BLOCKING) |
| D7 | §5.5 — `arch-dead-<context>.cypher` naming + dedicated loop | C6 majority | Required |
| D8 | §3 — drop "audit-orchestration unit" CREATE candidate | C7 majority | Required |
| D9 | §5 — `arch-ban-dangling-inv-anchor.cypher` conjoint with first PR | C8 silence-no-objection | Required |
| D10 | §4 — additive-extension doctrine sentence | C9 silence-no-objection | Required |
| D11 | §5 — vacuous-verb acceptability | C10 unanimous post-r2 | Required |
| D12 | §6 cadence — re-extract sequencing before dead-rule check | SOLID r1 | Required (small) |

## 4. Contested-points dispositions (RFC §9, final)

| # | Point | Disposition | Source |
|---|---|---|---|
| 1 | `last-audited:` leak? | Yes, moved to `docs/audit/<context>.toml` | C1 |
| 2 | Mandatory CREATE for audit-orchestration? | No. EXTEND captain CLI with `audit` subcommand. | C7 |
| 3 | Ship order vs verb-coverage-harvest? | Parallel ratification; first brief serializes on arch-check.sh edits with the X-ray delivery PR. | clean-arch r1 |
| 4 | Threshold N location? | `const AUDIT_STALENESS_MONTHS: u32 = 6` in captain Rust source | C1 |
| 5 | X-ray fallback if delayed? | Not CREATE-eligible. Fallback is manual derivation at slower cadence — the pre-X-ray current state. | clean-arch r1 |
| 6 | Zero-dead false-positive net? | Phase 1: `cargo clippy -D dead_code` + `cargo machete`; Phase 2: cfdb when reverse edge exists. ISP-correct two-stage. | C3 + SOLID r1 |
| 7 | Test-only abstractions? | Rule wording clarifies "pub trait in `src/` with no `impl` in `src/`" to avoid biting port traits with test doubles. No blanket cfg(test) exemption. | DDD r1 non-blocking |
| 8 | Allowlist liveness? | Route the liveness check to the single owning context's pass (`precommit_callers_gate`), not all per-context passes. `docs/public_api_allowlist.toml` is currently empty — first audit-pass primes it. | DDD r1 + rust-systems r1 |

## 5. Open follow-ups (not blocking ratification)

- **F1** — `serde_yaml = "0.9"` at `crates/orchestrator-runtime/Cargo.toml:55` is dead (rust-systems live find via cargo-machete; 0.103s). First audit-pass on orchestrator-runtime's context (likely `spawner.md` or `brief_lifecycle.md`) must REMOVE it. Pre-existing §5.5 violation per the operator's "even pre-existing are REMOVED" directive.
- **F2** — `docs/context-map.md` has a `brief_lifecycle → registry` gap (NodeClass/NodeId dependency undocumented). First brief_lifecycle audit-pass updates it as part of RECONCILE acceptance.
- **F3** — `docs/public_api_allowlist.toml` is currently empty (rust-systems r1 §5). First audit-pass on the `precommit_callers_gate` context primes it; the liveness check (allowlist entries without current external-consumer rationale = dead concept) attaches to that context's recurring passes.
- **F4** — Upstream `yg/graph-specs-rust` (or whatever owns cfdb's cypher dialect): file feature request for `:CALLED_BY` reverse edge OR sub-query negation. Once delivered, Phase 2 of D4 triggers.
- **F5** — Future `captain audit-queue` subcommand must observe the additive-extension doctrine (D10); first implementation should use the predicate-list pattern (SOLID B2 advisory).

## 6. Live evidence catalog

Files under `council/drift-audit-cadence/_evidence/`:

- `clean-arch-captain-responsibilities.txt` — captain CLI N=7 subcommands, zero trigger-composition logic
- `clean-arch-composition-root.txt` — arch-check.sh structure, 17 cypher rules, arch.yml single-step
- `clean-arch-spec-metadata.txt` — zero operational telemetry in any spec today
- `solid-brief-shape-srp.txt` — 8-verb SRP analysis
- `solid-trigger-ocp.txt` — signal composition extensibility
- `solid-isp-xray.txt` — X-ray interface analysis
- `ddd-spec-metadata-inventory.txt` — 38 specs' H1 inventory
- `ddd-cfdb-dead-rule-feasibility.txt` — 5 query patterns empirically tested negative
- `rust-systems-tooling-timing.txt` — graph-specs/cfdb/clippy/machete timings
- `rust-systems-empty-violations.txt` — cfdb empty-result behavior

## 7. Ratification

Council recommends the operator ratify the RFC with deltas D1–D12 applied. The RFC is then ready for dispatch into `doc-self-host-v0` (RFC text edits) and `agentry-self-host-v0` (the §5.5 Phase 1 arch-check.sh step + the first `arch-ban-dangling-inv-anchor.cypher` rule).

The first audit-pass slice — per RFC §6 phase-1 and convergent with RFC-verb-coverage-harvest §7 — is `brief_lifecycle.md` and includes:
- F1 (serde_yaml removal)
- F2 (context-map gap)
- The Phase 1 dead-detection step in `arch-check.sh`
- The first `INV-brief_lifecycle-*` anchors
- The dangling-INV-anchor meta-check

Status of RFC after delta application: **COUNCIL-REVIEWED (4-lens, 2026-05-23) — pending operator ratification.**
