# Reference index — v2-finale-fsm-collapse council

Quick-jump table of every file the council needs to read or cite. Path-prefixed for grep-ability.

## Doctrine (read first)

| Path | What it gives the council |
|---|---|
| `docs/PROPOSAL.md` | The v2 north star. "Methodology is data, not runtime." Anti-pattern: "No methodology in Rust." |
| `docs/architectural-control-loop.md` | Process for non-trivial features. Council mechanism (Step 2). Lens selection rules. Threshold table. |
| `docs/captain-doctrine.md` | Operator-side procedures. Redeploy protocol. Brief composition rules. |
| `docs/dogfood-protocol.md` | How briefs flow through the agentry-self-host-v0 team. |

## Prior council artifacts

| Path | What it gives the council |
|---|---|
| `council/lifecycle-state-machine/synthesis.md` | The 2026-05-02 council's decisions. What survives, what gets replaced. **Critical:** synthesis line 250 ("workflows-as-data is orthogonal — sits ABOVE the FSM") is the scoping decision this council reopens. |
| `council/lifecycle-state-machine/grill-transcript.md` | What was already grilled. Don't re-walk those branches. |
| `council/lifecycle-state-machine/clean-arch-r1.md` + `r2.md` | Clean-arch's prior position on hexagonal layering of FSM vs runtime. |
| `council/lifecycle-state-machine/rust-systems-r1.md` + `r2.md` | Rust-systems' prior position on enum shape, generics vs Arc<dyn>, retry budget. |
| `council/lifecycle-state-machine/solid-architect-r1.md` + `r2.md` | SOLID's prior position on the HashMap split-brain (already removed) and CCP/CRP. |
| `council/target_repo/synthesis.md` | Reference for the 7-lens council pattern at scale. Procedural template. |

## Issues

| # | Path / URL | What it gives the council |
|---|---|---|
| #397 | https://agency.lab:3000/yg/agentry/issues/397 | The user's framing. Pattern 3. Slicing (a-f). Wins enumeration. |
| #487 | https://agency.lab:3000/yg/agentry/issues/487 | First filing of the reattach gap. Should close as duplicate of #493. |
| #493 | https://agency.lab:3000/yg/agentry/issues/493 | Cleaner re-filing with two design alternatives noted. |
| #182 | https://agency.lab:3000/yg/agentry/issues/182 | Runner pivot. The "agentry holds primitives" framing. |
| #449 (closed) | https://agency.lab:3000/yg/agentry/issues/449 | F6b epic — the most recent state added to the FSM enum (`AwaitingCaptainDecision`). The council must decide how this state fits the new shape. |
| #436 | https://agency.lab:3000/yg/agentry/issues/436 | F6 — the parent of #449. Context for `AwaitingCaptainDecision`. |

## Specs (current state of the world)

| Path | What it gives the council |
|---|---|
| `specs/concepts/brief_lifecycle.md` | Current FSM concept doc. Slice f rewrites this. |
| `specs/concepts/brief_state_stream.md` | Storage contract. Mostly survives; data shape changes from `state.kind` to `state.node_id`. |
| `specs/concepts/brief_retry_budget.md` | Retry budget. Survives unchanged. |
| `specs/concepts/runner.md` | The #182 runner doctrine. Three catalogs: roles, workflows, vocabulary. Phases NOT in that list. |
| `specs/concepts/briefing.md` | Brief shape + dispatch. Mostly survives. |
| `specs/concepts/brief_contract.md` | Contract assertions, anchor types. Survives. |
| `specs/concepts/team.md` (if exists) — verify | Team topology spec. |
| `specs/dialect.md` | Spec format the council's output must conform to (graph-specs equivalence). |

## Code (current state of the split-brain)

| Path / line | What it gives the council |
|---|---|
| `crates/orchestrator-types/src/lifecycle.rs:67-130` | Current `BriefState` enum. The thing that gets collapsed. ~10 variants. |
| `crates/orchestrator-types/src/lifecycle.rs::handle()` | Pure FSM transition function. Becomes a topology walker. |
| `crates/orchestrator-runtime/src/daemon.rs:501::handle_brief` | Runtime DAG walker. Becomes the canonical executor. |
| `crates/orchestrator-runtime/src/daemon.rs:386-410` | Per-brief task spawn (orchestrator + projector). Mostly survives. |
| `crates/orchestrator-runtime/src/lifecycle_driver.rs::build_phase_gates` | The bridge code that maps topology → phase enum. **Becomes obsolete** — slice b (per #397) folds it into dispatch-time gate construction. |
| `crates/orchestrator-runtime/src/lifecycle_driver.rs::projector_task` | Per-brief projector. Survives; consumes a topology-aware FSM instead of phase-enum. |
| `crates/orchestrator-runtime/src/daemon_resume.rs` | Boot-time resume. Becomes much simpler — no per-state-variant logic, just "for each non-terminal brief, re-run the standard DAG walker pass over its trace stream". |
| `seed/topologies/agentry-self-host-v0.json` | The data side of the split-brain. **Becomes the only side.** |
| `crates/orchestrator-types/src/team.rs` (verify path) | TeamTopology types. Per #397 slice a, gains per-fan-in gate config. |

## cfdb queries (current ban rules)

```bash
ls .cfdb/queries/*.cypher
```

The council should propose at least 2 new ban rules:
1. **No hardcoded phase name strings** (`"verifying"`, `"reviewing"`, etc.) outside the topology JSON parser. Cypher pattern: search for string literals matching the phase names.
2. **No new `BriefState` variants except for the canonical 3** (Walking, Shipped, Failed). Cypher pattern: enforce the variant set.

Wait until the council settles the type shape (Q1) before drafting these.

## Memory (read for captain biases + prior decisions)

| File | Why |
|---|---|
| `feedback_agentry_is_runner_not_composer.md` | The framing #397 cites. Operator-confirmed. |
| `feedback_brief_sizing.md` | Why this council should split into a-f vertical slices, not one mega-brief. |
| `feedback_no_tech_debt_for_speed.md` | Every fix adds a fence. The cfdb ban rules are the fences for this refactor. |
| `feedback_claude_coder_biases.md` | What the structural fences (graph-specs + cfdb) catch that prose can't. |
| `feedback_internal_hygiene_equals_oss.md` | This refactor is OSS-grade hygiene. No two-track. |
| `feedback_human_directs_fleet_implements.md` | The user (operator) settles Q1-Q4 in /grill-me; the council formalizes. |

## Tools

| Tool | Why |
|---|---|
| `cfdb extract --workspace . --db /tmp/cfdb-agentry --keyspace agentry` | Get the current code-fact graph. Query for phase-enum variants, build_phase_gates callers, etc. |
| `cfdb query --db /tmp/cfdb-agentry --keyspace agentry '...'` | Confirm hypotheses about call chains during the council. |
| `bash scripts/arch-check.sh` | Verify the council's output spec is graph-specs-checkable. |
| `keepassxc-cli show -q --no-password -k /var/home/yg/agent-zero/key/claude.key -a Password -s /var/home/yg/agent-zero/claude.kdbx gitea/agency.lab-push` | (Captain only — for daemon redeploy when the brief eventually merges.) |

## Captain bookmarks (sessions worth recalling)

- `state:a0-session:2026-05-10-AFK-end-of-session` — the day this prep was authored. 12 v2 briefs shipped. Captain doctrine lessons logged.
- `state:a0-session:2026-05-10-target-repo-canonical-shipped` — the prior 7-lens council that is the procedural template.
- `state:a0-session:2026-05-09-glean-v0-shipped-agentry-update-filed` — context on the broader v2 push.
