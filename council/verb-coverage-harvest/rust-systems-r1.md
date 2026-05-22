# Rust-Systems / Tooling-Reality Lens — Round 1 (independent)

**Scope:** ground the verb-coverage-harvest proposal in what the *paired tools actually do today*, and propose a self-enforcing, dogfooded mechanism that does not spawn a second parser.

**Verification base:** `develop` tip. All claims below were checked by file read + grep, cited file:line.

---

## 1. The drift gap, stated precisely

graph-specs enforces **exactly one** of its four advertised equivalence levels against this corpus:

- **Level 1 (Concept ⟺ `pub type`):** LIVE. The Rust reader parses top-level `pub struct/enum/trait/type` only and "ignores impl/fn/const/static" (`docs/archaeology/redis/08-graph-specs-and-cfdb-paired-tools.md:30`). `graph-specs check` = `0 violations` means *every named concept has a pub type and vice-versa* — nothing more.
- **Level 2 (Signature, fenced-rust blocks):** DORMANT. `grep -rl '```rust' specs/concepts/` = **0 files**. The only 4 fenced blocks in the entire corpus are in `brief_lifecycle.md:547/555/579/590` and are ` ``` ` / ` ```text ` (an ASCII state diagram), not rust. No signature is anchored anywhere.
- **Level 3 (Relationship, `- implements:/depends on:/returns:` bullets):** BARELY LIVE. `implements:` = **0**, `returns:` = **0**, `depends on:` = **15**, confined to 3 files (`brief_contract.md`, `profile.md`, `brief_lifecycle.md`). And every `depends on:` target is a **type** (`BriefId`, `Assertion`, `GatePolicy`, `NodeId`…), i.e. type→type edges, never a verb. Verbs are uncovered even where level 3 is used.
- **Level 4 (Bounded context ⟺ crate set):** the spec H1 prose carries it ("Distinct from…"), but graph-specs's mechanical check is the level-1 name set; the boundary is human-readable, not gated.

**Consequence — the verb black hole.** `daemon.rs` is 2,643 LOC, **0 pub types** (`grep -cE '^\s*pub (struct|enum|trait|type)' daemon.rs` = 0), 31 functions carrying the system's load-bearing verbs: `handle_brief` (`daemon.rs:1126`), `compose_meta_verdict` (`:2202`), `await_fsm_settled` (`:1023`), `emit_intake_reject` (`:1974`), `resolve_rework_target` (`:2451`), `mint_permit` (`:2464`). The whole file is **invisible to the vaccine** — graph-specs anchors zero of it. Same for `lifecycle_driver.rs` (695 LOC, 0 pub types: `projector_task:81`, `emit_terminal_verdict:291`, `cleanup_failed_brief:403`, `derive_entry_node:677`). `watchdog.rs` (1,058 LOC) has 4 pub types but its verbs — `judge_row:227`, `kill_container:1041`, `project_event_to_signal:464` — are unanchored.

Spot-check: of 9 load-bearing verbs, only `handle_brief` (4 files), `projector_task` (2), `emit_intake_reject`/`cleanup_failed_brief`/`kill_container` (1 each, as *prose mentions*) appear in any spec; `compose_meta_verdict`, `await_fsm_settled`, `resolve_rework_target`, `judge_row` appear in **none**. And even the "mentioned" ones are free-text prose, not a graph-specs-parsed anchor — the tool can't see them because they're not `pub type`.

This is the debt: **behavioral surface area grows in fn-space, the vaccine only inoculates type-space.** The spawner.md exemplar is the workaround — its `#### Operational invariants (not enforced by graph-specs)` (`spawner.md:185-268`) is 8 hand-written prose contracts precisely because graph-specs can't reach them.

---

## 2. What cfdb can ACTUALLY express today (the central reality)

cfdb's fact model, as exercised across the 14 live rules:

- **Node `:Literal`** — `value`, `crate`, `file`, `line`, `col`, `is_test`. (7 rules.) RFC-041 §6: attribute-embedded strings (`#[doc=…]`) and comments are out of scope; only real string-literal *expressions* are seen.
- **Node `:Item`** — `qname`, `kind` (e.g. `"type_alias"`, `"fn"` — confirmed by `arch-ban-briefstate-variants.cypher:34` `i.kind = "type_alias"` and CLAUDE.md's `RETURN i.qname, i.kind`), `crate`, `file`, `line`, `is_test`. (6 rules.)
- **Node `:CallSite`** — `callee_path`, `file`, `line`, `is_test`. (used in 4 rules.)
- **Edge `:Item-[:INVOKES_AT]->:CallSite`** — caller→callsite. This is the ONLY edge in the model and it **already exists** (`arch-ban-unwrap-in-prod.cypher:34`, `arch-ban-process-exit-outside-bin.cypher:28`, `arch-ban-parse-target-repo-free-fn.cypher:40`, `arch-ban-target-repo-slug-free-fn.cypher:52`).

**The expressiveness boundary, exactly:**

- **CALLER-side scoping by qname is possible.** `caller.qname` is on the edge's source `:Item`, so a rule can say "`unwrap` called from any fn whose qname is NOT `X`" — caller-side exemptions work (`parse-target-repo-free-fn` does exactly this).
- **CALLEE-side receiver-type qualification is IMPOSSIBLE.** `cs.callee_path = "new"` carries the method name only, WITHOUT the receiver type. This is the load-bearing fact in `arch-ban-podman-outside-spawner.cypher:27-35`: matching `tokio::process::Command::new` via the call graph "would also catch `String::new`, `Vec::new`, and every other `T::new` … intractable." Hence the `:Literal "podman"` proxy (RFC-041) instead of a call-graph match.

So today cfdb mechanizes two invariant *shapes*:
1. **Literal-shape** — a specific string value appears (or must not) in scoped files. (podman, phase-name-strings, `$`-in-redis, cfdb-cache-path, brief-label, container-name.)
2. **Callee-name-shape + caller-qname scope** — a method *named* X is called from a fn whose qname is (not) Y. (unwrap, process::exit, free-fn parse bans.)

It CANNOT mechanize:
3. **Receiver-typed data-flow** — "the reaper must build `RedisInventory` from a *dedicated* connection, not a `.clone()` of the dispatch manager." This is why `scripts/arch-check.sh:50-85` carries **two grep fences** (reaper + projector dedicated-connection) that *explicitly cite* the `:CallSite` receiver-type limit (`arch-check.sh:57`, `:75`). 4 more greps follow (`arch-check.sh:87-144`): RoleStarted-emit, dream_listener no-XADD, dream_listener triggers-emit, synthesize_meta_brief-stays-non-async. **All 6 greps are verb/transition/data-flow invariants cfdb can't reach.**

---

## 3. Invariant class → which tool can fence it (the headline table)

| # | Invariant class | Example (from this repo) | Mechanizable TODAY by | Needs a tool feature |
|---|---|---|---|---|
| 1 | Concept ⟺ pub type | "every spec concept is a pub type" | **graph-specs L1** (live) | — |
| 2 | Literal presence/absence, file-scoped | ban `"podman"` outside substrate (`podman.cypher`) | **cfdb `:Literal`** (live) | — |
| 3 | Callee-name + caller-qname scope | ban `.unwrap()` in prod fns (`unwrap.cypher`) | **cfdb `:CallSite`+`INVOKES_AT`** (live) | — |
| 4 | pub fn / verb ⟺ spec anchor | "`compose_meta_verdict` is cited by a spec verb-bullet" | **NOTHING** | graph-specs **verb-anchoring** (L2/L3 extended to `pub fn`) |
| 5 | FSM transition ⟺ spec | "Verifying→Reworking emit survives" | partial: grep on emit literal (`arch-check.sh:99`) | graph-specs transition-anchoring |
| 6 | Receiver-typed data-flow | reaper uses dedicated conn, not `conn.clone()` (`#748`) | **NOTHING** (6 greps stand in) | cfdb Phase-B: receiver-type on `:CallSite` |
| 7 | fn-signature shape (async-ness, arg count) | `synthesize_meta_brief` must stay non-async (`arch-check.sh:139`) | grep proxy | cfdb `:Item` async/sig attrs, OR graph-specs L2 fenced-rust |
| 8 | Drift X-ray (pub fns NOT cited by any spec) | "which of daemon.rs's 31 fns has no spec" | **cfdb half only** (`:Item kind=fn`) | the spec-side half — see §4 |

Rows 4, 5, 7 are the verb-coverage-harvest target. Row 6 is the bigger prize and is a cfdb (not graph-specs) extension.

---

## 4. My proposed mechanism (self-enforcing + dogfooded, no second parser)

**The split-brain trap to avoid:** a naive "verb X-ray" reads `specs/concepts/*.md`, parses out cited verbs, and diffs against code's pub fns. That **second markdown parser is a split-brain with graph-specs** — the moment the spec dialect evolves (graph-specs adds a bullet kind, changes heading semantics), the X-ray's parser drifts and the two tools disagree about what a spec "says." CLAUDE.md's own anti-split-brain rule and `08-…paired-tools.md:24` ("pure mechanical parse-and-compare, no LLM") both forbid this. **There must be exactly one spec parser, and it is graph-specs's.**

**Proposal — make verb-anchoring a first-class graph-specs capability, and let cfdb own the code-side X-ray. No new parser, no new tool.**

### 4a. graph-specs gains "verb-anchoring" (additive, in `yg/graph-specs-rust`)
Today the Rust reader extracts `pub type` nodes and the markdown reader extracts `## concept` nodes + `depends on:` bullets. Extend BOTH readers symmetrically:
- **Markdown side:** a new relationship bullet `- verb: <fn_name>` (or reuse a `#### Verbs` block) under a concept H2, declaring "this concept's behavior is realized by these pub fns." This is a *dialect addition*, parsed by the SAME markdown reader — not a fork.
- **Rust side:** the reader already walks the AST; have it additionally collect top-level `pub fn`/`pub async fn` names (it currently *ignores* `fn` per `08:30`). This is the smallest possible reader change — collect a node kind it currently drops on the floor.
- **Equivalence check:** Level-2-lite — "every `- verb:` in a spec resolves to a `pub fn` in the bounded-context's crate set, and (opt-in, per-spec) every `pub fn` in that crate set is cited by some `- verb:`."

**Cost assessment: this is ADDITIVE, not a rewrite.** graph-specs is already a deterministic AST-walk + markdown-parse + set-diff. Adding `pub fn` to the collected Rust node kinds and one bullet kind to the markdown grammar is bounded work in one repo (`yg/graph-specs-rust`, rev `ecaedb9` in `.cfdb/graph-specs.rev`). It does NOT touch agentry's code; it changes one tool. The risk is grammar-design (do verbs hang off concepts or get their own section?), not implementation scale.

**Why graph-specs and not cfdb for rows 4/5:** because the *spec side* is the authority on intent, and graph-specs is the only thing that should ever parse `specs/`. Putting verb-anchoring in graph-specs keeps the single-parser invariant.

### 4b. The drift X-ray is a cfdb query, not a new binary
Row 8 — "which pub fns in crate C are NOT cited by any spec" — decomposes into two fact sets:
- **Code facts:** cfdb already has them. `MATCH (i:Item) WHERE i.kind = 'fn' AND i.crate = 'orchestrator-runtime' AND i.is_test = false RETURN i.qname` enumerates every prod fn. (Pub-only filter needs a `visibility` attr on `:Item`; if absent today, that's a *one-field* cfdb extractor addition, not a parser.)
- **Spec facts:** produced by 4a's verb-anchoring — i.e. graph-specs already knows the cited-verb set once 4a lands. The X-ray is then `code_fns − cited_verbs`, computed by **whichever tool already holds both halves**: graph-specs (it has the spec verbs from 4a; it can ask cfdb's extracted `:Item` set, OR cfdb exports the fn list as locked facts à la `08:34-39`'s `cross-locked.json`). **No third process parses markdown.**

So the X-ray is: graph-specs verb-coverage report = `pub fns extracted by graph-specs's Rust reader` MINUS `verbs cited by markdown`. **Both halves come from graph-specs's existing two readers** once 4a adds `pub fn` collection. cfdb is not even strictly required for the X-ray — it's required for row-6 data-flow, which is its own track.

### 4c. Compile/runtime cost
- graph-specs runs every PR already (`arch.yml:14`). Adding `pub fn` collection is O(AST nodes) — negligible over the existing walk. No new CI step.
- The X-ray as a `graph-specs check --verbs` mode reuses the same single parse. Zero marginal compile cost in agentry; the cost is the one-time graph-specs feature PR.

---

## 5. Dogfooding verdict

**Sound, with one named hazard.** This is cross-dogfood in the canonical sense: agentry's spec corpus drives a graph-specs feature (verb-anchoring), and graph-specs then checks agentry. `08:34-39` already prescribes the right shape — **lock the extracted facts as bytes-on-disk (`cross-locked.json`), NOT a SHA pin + lockstep cron** ("Humans doing what the binary should do").

**Hazard: version lockstep at the rev pins.** `.cfdb/graph-specs.rev` = `ecaedb9`, `.cfdb/cfdb.rev` = `0d97e1b`. The moment 4a lands in graph-specs, agentry must bump `graph-specs.rev` AND introduce `- verb:` bullets in the SAME PR, or CI installs a graph-specs that expects a dialect agentry hasn't adopted (or vice-versa). Mitigation: the new `- verb:` check must be **opt-in per spec** (a spec without verb bullets is L1-only, exactly as today) so the rev bump is non-breaking; verbs get added spec-by-spec, one PR each, mirroring the "one ban rule per PR" discipline in `.cfdb/README.md:27-30`. That makes the dogfood loop incremental, not a flag-day.

**Second-parser / split-brain risk: LOW *if* 4a is honored, HIGH if the X-ray ships as a standalone tool.** The single biggest way this proposal goes wrong is someone writing a quick Python/Rust script that re-greps `specs/concepts/` for verb mentions to build the X-ray "without waiting for graph-specs." That instantly creates the second spec parser CLAUDE.md forbids. **The X-ray MUST be a graph-specs subcommand/mode, full stop.** I will dissent against any draft that proposes a separate fact-extractor over `specs/`.

---

## 6. Dissent flags for the draft I haven't seen
1. If the draft proposes anchoring verbs via **cfdb** (`:Item kind=fn` regex over qnames) rather than graph-specs: that puts code-shape in charge of intent and still leaves the *spec side* unparsed — you'd be matching fn-name regexes, not checking "does a spec cite this verb." Reject; verb→spec equivalence is graph-specs's job (the vaccine), cfdb is the x-ray.
2. If the draft proposes a new `specs/` parser of any kind: reject as split-brain (§5).
3. If the draft conflates row-6 (receiver-typed data-flow, a cfdb Phase-B `:CallSite` receiver-type field) with row-4 (verb-anchoring, a graph-specs feature): they're different tools and different efforts. The 6 greps in `arch-check.sh` are mostly row-6/row-7; verb-anchoring (row-4) does NOT retire them — only a cfdb receiver-type extension does. Don't oversell verb-anchoring as eliminating the grep fences.

— rust-systems lens, R1
