# clone() Audit — EPIC #837 Phase 1

## Methodology

### Extraction

The agentry workspace was extracted into a cfdb keyspace with:

```
cfdb extract --workspace . --db /tmp/cfdb --keyspace agentry
```

Output: `extract: 21141 nodes, 19342 edges` saved to `/tmp/cfdb/agentry.json`.

### Schema probing

cfdb's query language exposes node properties via dot-notation on a generic
match variable. The `MATCH (n) RETURN DISTINCT n.kind` probe revealed the
available node kinds; `CallSite` (label) and `kind = "call"` or
`kind = "method"` are the two variants for call-site nodes. Key properties
available on `CallSite` nodes: `callee_last_segment`, `callee_path`,
`caller_qname`, `file`, `line`, `kind`, `is_test`. The `receiver_type` field
returned `null` for every node — cfdb's current schema does not resolve
receiver types (see **cfdb gaps**).

Probe queries run:

```cypher
MATCH (n) RETURN DISTINCT n.kind LIMIT 30
```

```cypher
MATCH (n) WHERE n.kind = "call" RETURN n.file, n.line, n.callee_last_segment, n.receiver_type LIMIT 5
```

### Inventory queries

Total clone call sites across the workspace:

```cypher
MATCH (n) WHERE n.callee_last_segment = "clone"
RETURN n.file, n.line, n.caller_qname
ORDER BY n.file, n.line
```

Per-file clone counts (used to drive per-crate rollup):

```cypher
MATCH (n) WHERE n.callee_last_segment = "clone"
RETURN n.file, count(n) AS clone_count
ORDER BY clone_count DESC
```

Crate attribution was derived from the file path prefix
`/workspace/crates/<crate-name>/`. No `n.crate` property exists on CallSite
nodes; the file path is the only crate signal in the current schema.

---

## Workspace totals

The workspace contains **357 `.clone()` call sites** across 8 crates.

| crate | clone count | one-line note |
|---|---|---|
| orchestrator-runtime | 222 | daemon dispatch loop, FSM driver, spawner, seed data |
| orchestrator-types | 41 | lifecycle FSM match arms (handle + advance_walker) |
| orchestrator-dashboard | 38 | Redis fan-out store handlers, view rendering |
| agentry-role-runtime | 25 | audit/CI runner bins, precommit gate, lib utilities |
| orchestrator-infra | 15 | Redis I/O key clones for error payloads, lesson store |
| coder-precommit | 11 | git-op bins, payload field capture |
| quality-fast | 4 | reverse-dep closure BFS traversal |
| trace-query | 1 | Redis stream value extraction |

---

## Patterns

### Pattern 1 — ConnectionManager fan-out clone

- **Recognition rule** — `.clone()` called on a `ConnectionManager` binding (or
  `self.inner.conn`) at the top of an async fn to obtain a per-handler mutable
  handle; the original binding is not used for that request.
  Cypher fragment: `WHERE n.callee_last_segment = "clone" AND n.file =~
  ".*store\\.rs|.*redis_io\\.rs|.*projector\\.rs"` (approximate — file-path
  filter as proxy for receiver type).
- **Count** — approximately 35 sites (store.rs ×16, localpodman.rs ×9,
  projector.rs ×3, plus scattered sites in runtime and infra).
- **Examples**
  - `crates/orchestrator-dashboard/src/store.rs:121` — `let mut conn =
    self.inner.conn.clone();` at the top of `fetch_recent_verdicts`
  - `crates/orchestrator-dashboard/src/store.rs:153` — same pattern in
    `fetch_verdict_for`
  - `crates/orchestrator-runtime/src/spawner.rs:163` —
    `crate::lifecycle_redis::RedisStateProjector::new(conn.clone(),
    brief.id.clone())` to give the projector its own connection handle
- **Recommended fence layer** — `legitimate — leave alone`. redis-rs documents
  `ConnectionManager::clone()` as the intended API for sharing a multiplexed
  async connection across handlers; the clone is O(1) (Arc increment). A
  connection-per-call alternative would regress performance.

---

### Pattern 2 — FSM transition newtype-field clone

- **Recognition rule** — `.clone()` called on a String-backed newtype (`NodeId`,
  `AgentId`, `RoleName`) while destructuring a match arm whose scrutinee is a
  reference (`&BriefState` or `&BriefEvent`), in order to move the field into
  the returned new state struct.
  Cypher fragment: `WHERE n.callee_last_segment = "clone" AND
  n.file =~ ".*/lifecycle\\.rs" AND n.caller_qname =~ ".*::handle|.*::advance_walker"`.
- **Count** — approximately 50 sites (lifecycle.rs ×38, lifecycle_driver.rs
  build_walk_config/derive_entry_node ×6, plus related driver clones).
- **Examples**
  - `crates/orchestrator-types/src/lifecycle.rs:409` —
    `node_id: NodeId(role_name.clone())` in the `(Submitted, CoderStarted)`
    transition arm; `role_name` is bound from `&BriefEvent::CoderStarted {
    role_name, .. }`
  - `crates/orchestrator-types/src/lifecycle.rs:412` —
    `RunData::Coder { agent_id: agent_id.clone() }` in the same arm
  - `crates/orchestrator-runtime/src/lifecycle_driver.rs:634` —
    `let from = NodeId(edge.from.name.0.clone())` when building the `adjacency`
    map in `build_walk_config`
- **Recommended fence layer** — `cypher:arch-ban-clone-fsm-newtype-field`.
  WHERE clause sketch: `n.callee_last_segment = "clone" AND
  n.caller_qname =~ ".*lifecycle.*::(handle|advance_walker|build_walk_config)"`.
  Fix direction: take `BriefState` and `BriefEvent` by value in `handle()` so
  inner fields can be moved instead of cloned; or newtype the inner strings as
  `Arc<str>` so clone is O(1).

---

### Pattern 3 — Seed data RoleRef cascade clone

- **Recognition rule** — `.clone()` called on an `AgentRole`'s `name` or
  `version` fields multiple times within a single seed-construction function to
  produce several `RoleRef { name: <role>.name.clone(), version: <role>.version }`
  instances for one `TeamTopology`.
  Cypher fragment: `WHERE n.callee_last_segment = "clone" AND
  n.file =~ ".*/seed\\.rs" AND n.caller_qname =~ ".*seed_m0"`.
- **Count** — 31 sites in `crates/orchestrator-runtime/src/seed.rs`.
- **Examples**
  - `crates/orchestrator-runtime/src/seed.rs:555` —
    `name: echo.name.clone()` in the first `RoleRef` for `echo_team.roles`
  - `crates/orchestrator-runtime/src/seed.rs:560` —
    `name: echo.name.clone()` again for `echo_team.terminal_role`
  - `crates/orchestrator-runtime/src/seed.rs:656` —
    `name: speaker.name.clone()` in `speaker_listener_team.roles[0]`
- **Recommended fence layer** — `cypher:arch-ban-clone-seed-roleref`.
  WHERE clause sketch: `n.callee_last_segment = "clone" AND
  n.file =~ ".*/seed\\.rs"`.
  Fix direction: introduce a `fn role_ref(role: &AgentRole) -> RoleRef` helper
  that calls `.clone()` once and documents it; or store `Arc<str>` inside
  `RoleName` so every clone is O(1) and the pattern becomes unambiguously cheap.

---

### Pattern 4 — Pre-spawn task-capture clone cascade

- **Recognition rule** — a cluster of `.clone()` calls on shared-state bindings
  (`conn`, `signing_key`, `executor`, `cfg`, `brief.id`) immediately before a
  `tokio::spawn(async move { ... })` or a `.map(|_| async move { ... })` that
  captures them.
  Cypher fragment: `WHERE n.callee_last_segment = "clone" AND
  n.caller_qname =~ ".*daemon.*::run|.*spawner.*::run_agent"`.
- **Count** — approximately 25 sites (daemon.rs `run` ×25, localpodman.rs ×9 in
  the executor adapter fan-out).
- **Examples**
  - `crates/orchestrator-runtime/src/daemon.rs:549` —
    `let conn_clone = conn.clone()` (ConnectionManager — legitimate Arc clone)
  - `crates/orchestrator-runtime/src/daemon.rs:551` —
    `let cfg_clone = cfg.clone()` (`&Config` dereferenced and cloned — full
    struct copy on each brief iteration)
  - `crates/orchestrator-runtime/src/spawner.rs:163` —
    `conn.clone()` passed to `RedisStateProjector::new` before the spawn-refused
    early-return path
- **Recommended fence layer** — `clippy:clone_on_ref_ptr` for the Arc-typed
  fields (`conn`, `state`, `executor`, `signing_key`): the lint flags
  `x.clone()` on `Arc<T>` and asks for `Arc::clone(&x)`, making the
  shared-ownership intent explicit. The `cfg.clone()` (a plain `Config` struct)
  is a separate concern: it should be `Arc<Config>` so the per-brief copy
  becomes O(1); that structural fix is a Phase 3b cypher rule candidate
  (`cypher:arch-ban-clone-config-per-brief`, WHERE clause sketch: `n.callee_last_segment = "clone" AND
  n.caller_qname =~ ".*::run" AND n.file =~ ".*/daemon\\.rs"`).

---

### Pattern 5 — Owned-value clone into error or constructor field

- **Recognition rule** — `.clone()` called on a local `String` (often the result
  of a `format!()`) or a `BriefId`/`RoleName` binding to move it into an error
  struct field or an owned-struct constructor, when the original binding is not
  used after the `?` or the construction expression.
  Cypher fragment: `WHERE n.callee_last_segment = "clone" AND
  (n.file =~ ".*/redis_io\\.rs" OR n.file =~ ".*/workspace\\.rs")`.
- **Count** — approximately 20 sites (redis_io.rs ×6 key-into-NotFound,
  workspace.rs ×5 brief_id-into-BriefWorkspace, daemon.rs emit_intake_reject ×4,
  lifecycle_driver.rs BriefStateRecord ×3).
- **Examples**
  - `crates/orchestrator-infra/src/redis_io.rs:87` —
    `key: key.clone()` inside `ok_or_else(|| Error::NotFound { kind: "brief",
    key: key.clone() })` where `key` is the `format!()` result and is not used
    after the `?`; `key` could be moved into the closure instead
  - `crates/orchestrator-runtime/src/workspace.rs:250` —
    `BriefWorkspace { brief_id: brief_id.clone(), host_path: ... }` in
    `for_brief`; `brief_id` is a `&BriefId` ref so a clone is required, but
    the function could accept an owned `BriefId`
  - `crates/orchestrator-runtime/src/daemon.rs:2021` —
    `Verdict::new(brief.id.clone(), VerdictKind::Failed).with_reason(detail.clone())`
    in `emit_intake_reject`; both clones are avoidable if `Verdict::new` takes
    `&BriefId`
- **Recommended fence layer** — `cypher:arch-ban-clone-into-error-constructor`.
  WHERE clause sketch: `n.callee_last_segment = "clone" AND
  (n.file =~ ".*/redis_io\\.rs" OR n.caller_qname =~ ".*emit_intake_reject|.*for_brief")`.
  Fix direction: change `Verdict::new` and `Error::NotFound` to accept `&BriefId`
  / `&str`; change `for_brief` to take `BriefId` by value; use `ok_or_else(move
  || ...)` closures to move the local key string instead of cloning it.

---

### Pattern 6 — Large struct full clone before in-place mutation

- **Recognition rule** — `.clone()` called on an `AgentRole` (or a similarly
  large Config-style struct) to obtain a mutable owned copy that is then mutated
  field-by-field and returned; the input reference is still needed for comparison
  after mutation.
  Cypher fragment: `WHERE n.callee_last_segment = "clone" AND
  n.caller_qname =~ ".*(merge_role_with_packs|augment_role_with_profile|resolve_role_with_packs)"`.
- **Count** — 5 sites in spawner.rs and role.rs.
- **Examples**
  - `crates/orchestrator-types/src/role.rs:316` —
    `let mut merged = role.clone()` at the top of `merge_role_with_packs`; the
    function takes `role: &AgentRole` and immediately deep-copies the entire
    struct
  - `crates/orchestrator-runtime/src/spawner.rs:1136` —
    `let mut role_clone = role.clone()` in `augment_role_with_profile`; the
    clone is only reached when `extra_packs` is non-empty
  - `crates/orchestrator-runtime/src/spawner.rs:1182` —
    `return Ok(role.clone())` in `resolve_role_with_packs` fast path when
    `tool_packs` is empty; the entire `AgentRole` is deep-copied just to return
    a no-op case
- **Recommended fence layer** — `cypher:arch-ban-clone-large-role-merge`.
  WHERE clause sketch: `n.callee_last_segment = "clone" AND
  n.caller_qname =~ ".*(merge_role_with_packs|augment_role_with_profile|resolve_role_with_packs)"`.
  Fix direction: change `merge_role_with_packs` to accept `AgentRole` by value
  (callers already hold owned values at call site); extract the fast-path no-op
  in `resolve_role_with_packs` to return the input without cloning (return
  `Ok(role_owned)` rather than `Ok(role.clone())`).

---

### Pattern 7 — FSM error-path closure clone (InvalidTransition)

- **Recognition rule** — `state.clone()` and `event.clone()` captured by a
  closure `let invalid = || Err(Box::new(InvalidTransition { from: state.clone(),
  event: event.clone() }))` that is defined at the top of `handle()` and only
  invoked on unreachable/invalid transition branches. Both clones happen inside a
  `FnMut` closure that borrows the outer `&BriefState` and `&BriefEvent`
  references.
  Cypher fragment: `WHERE n.callee_last_segment = "clone" AND
  n.caller_qname =~ ".*::handle$" AND n.file =~ ".*/lifecycle\\.rs" AND
  n.line < 380`.
- **Count** — 4 sites in `crates/orchestrator-types/src/lifecycle.rs` (two per
  `handle()` invocation of the `invalid()` closure construction site; the
  closure itself is called only on invalid paths).
- **Examples**
  - `crates/orchestrator-types/src/lifecycle.rs:366` —
    `from: state.clone()` in `InvalidTransition` inside the `invalid` closure
  - `crates/orchestrator-types/src/lifecycle.rs:367` —
    `event: event.clone()` in the same closure
  - `crates/orchestrator-types/src/lifecycle.rs:377` —
    same closure re-use in `handle()`'s universal-abort block
- **Recommended fence layer** — `cypher:arch-ban-clone-fsm-err-path`.
  WHERE clause sketch: `n.callee_last_segment = "clone" AND
  n.caller_qname =~ ".*lifecycle.*::handle$" AND n.line < 380`.
  Fix direction: take `state: &BriefState` and `event: &BriefEvent` by value in
  `handle()`; the `InvalidTransition` can then hold the original values without
  a clone on the error path (happy paths become moves). Alternatively, store
  `Arc<BriefState>` and `Arc<BriefEvent>` so error-path clones are O(1).

---

## cfdb gaps

1. **Receiver concrete type resolution** — `n.receiver_type` is absent from
   every `CallSite` node (returned `null` in schema probing). Without it, cfdb
   cannot distinguish `Arc<T>::clone()` (O(1) ref-count bump) from
   `String::clone()` (heap allocation) or `AgentRole::clone()` (deep struct
   copy). Patterns 1, 2, and 4 all require receiver-type information to write
   precise WHERE clauses that exclude legitimate Arc fan-out clones while
   catching String/struct clones.

2. **Enclosing scope — async block boundary** — cfdb has no notion of "this
   call-site is inside a `tokio::spawn(async move { ... })`". Pattern 4's
   (pre-spawn task-capture) WHERE clause is approximated by caller function name;
   a scope-aware query would be needed to mechanically identify all clone() calls
   that feed into an `async move` capture, regardless of caller.

3. **Post-clone liveness of the original binding** — cfdb cannot determine
   whether the variable being cloned is live after the clone. Pattern 5
   (`key.clone()` into `ok_or_else`) is only redundant when `key` is dead after
   the `?` operator; a dataflow-aware query would identify these automatically
   without per-site manual review.

4. **Loop-body enclosing scope** — Pattern 3 (seed cascade) and Pattern 2 (FSM
   field clone) are partly identified by function name, not by whether the clone
   is inside a for-loop body. A scope-aware cfdb could restrict the rule to
   clones inside loop bodies (reducing false positives in non-loop callers of the
   same function).

---

## Recommended rollout

### Phase 2 (clippy)

- **Pattern 4 (Arc fields in pre-spawn capture)** — enforce
  `clippy:clone_on_ref_ptr` (restriction group) workspace-wide to flag
  `arc_value.clone()` and require `Arc::clone(&arc_value)` style. This signals
  ownership intent and separates cheap Arc clones from structural clones at a
  glance; it does not reduce allocations but makes audit tooling simpler.
  Note: this lint fires on every Arc clone including legitimate ConnectionManager
  clones (Pattern 1); add `#[allow(clippy::clone_on_ref_ptr)]` to the redis-rs
  handler sites after confirming receiver type.

### Phase 3b (cypher)

Ordered by existing-violation count ascending (smallest cleanup first):

1. **Pattern 7 — FSM error-path closure clone** (~4 sites).
   `cypher:arch-ban-clone-fsm-err-path`.
   WHERE: `n.callee_last_segment = "clone" AND n.caller_qname =~ ".*lifecycle.*::handle$" AND n.line < 380`.
   Fix: take state/event by value in `handle()` or use `Arc` newtypes.

2. **Pattern 6 — Large struct clone before in-place mutation** (~5 sites).
   `cypher:arch-ban-clone-large-role-merge`.
   WHERE: `n.callee_last_segment = "clone" AND n.caller_qname =~ ".*(merge_role_with_packs|augment_role_with_profile|resolve_role_with_packs)"`.
   Fix: accept `AgentRole` by value in merge functions; remove no-op fast-path
   clone in `resolve_role_with_packs`.

3. **Pattern 5 — Owned-value clone into error or constructor field** (~20 sites).
   `cypher:arch-ban-clone-into-error-constructor`.
   WHERE: `n.callee_last_segment = "clone" AND (n.file =~ ".*/redis_io\\.rs" OR n.caller_qname =~ ".*emit_intake_reject|.*for_brief")`.
   Fix: `Verdict::new` and `Error::NotFound` accept `&BriefId`/`&str`; `ok_or_else(move || ...)` closures move local keys.

4. **Pattern 4 (Config struct sub-pattern) — per-brief Config deep copy** (~10 sites).
   `cypher:arch-ban-clone-config-per-brief`.
   WHERE: `n.callee_last_segment = "clone" AND n.caller_qname =~ ".*::run$" AND n.file =~ ".*/daemon\\.rs"`.
   Fix: wrap `Config` in `Arc<Config>` so every clone is O(1).

5. **Pattern 3 — Seed data RoleRef cascade** (~31 sites).
   `cypher:arch-ban-clone-seed-roleref`.
   WHERE: `n.callee_last_segment = "clone" AND n.file =~ ".*/seed\\.rs"`.
   Fix: introduce `fn role_ref(r: &AgentRole) -> RoleRef` helper; or intern
   `RoleName` as `Arc<str>`.

6. **Pattern 2 — FSM transition newtype-field clone** (~50 sites).
   `cypher:arch-ban-clone-fsm-newtype-field`.
   WHERE: `n.callee_last_segment = "clone" AND n.caller_qname =~ ".*lifecycle.*::(handle|advance_walker|build_walk_config)"`.
   Fix: take `BriefState`/`BriefEvent` by value in `handle()`; intern
   `NodeId`/`AgentId` as `Arc<str>` to make clones O(1).

### Phase 3a (spec)

Clone policy doctrine is cross-cutting: Pattern 2 lives inside the
`brief_lifecycle.md` bounded context (FSM transitions), Pattern 3 inside
`registry.md` (AgentRole/TeamTopology construction), Pattern 5 inside
`shared_kernel.md` (BriefId ownership) and `spawner.md` (Verdict construction),
and Pattern 6 inside `spawner.md` and `registry.md`. Extending any one of these
specs to cover clone policy would blur its bounded context with infrastructure
ownership concerns that span multiple contexts.

`CREATE specs/concepts/clone_policy.md` is justified. Specs considered and
rejected for extension:

- `specs/concepts/brief_lifecycle.md` — documents FSM state semantics, not
  cross-cutting ownership or memory policy; adding clone doctrine here would mix
  protocol-level and implementation-level concerns.
- `specs/concepts/shared_kernel.md` — intentionally kept minimal (primitive types
  only); clone policy is not a type definition.
- `specs/concepts/spawner.md` — scoped to container substrate and spawn
  lifecycle; Verdict and AgentRole ownership spans multiple bounded contexts.
- `specs/concepts/registry.md` — covers AgentRole/TeamTopology structure and
  registry semantics; not the right place for workspace-wide ownership doctrine.
