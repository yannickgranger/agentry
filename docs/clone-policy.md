# Clone policy

This document governs the discipline of `.clone()` call sites across the workspace — when a clone is doctrine-correct, when it is a structural smell, and how each pattern is enforced (clippy lint, cfdb cypher rule, or documented exception). This doc lives in `docs/` rather than `specs/concepts/` because clone policy is cross-cutting pattern doctrine, not concept-level type doctrine — graph-specs (per `specs/dialect.md`) gates `specs/concepts/` on per-H2 code equivalence, which a pattern-named policy spec cannot satisfy. Phase 3b cypher rules cite this doc by path.

## Shared multiplexed connection clone

**Doctrine** — Cloning a `ConnectionManager` handle to obtain a per-handler mutable connection is the intended redis-rs API and is doctrine-correct; do not suppress or replace these clones.

**Why** — `ConnectionManager::clone()` is an O(1) Arc increment; the alternative (one connection per call) would regress performance. This is documented in `docs/clone-audit.md` Pattern 1.

**Recognition** — `.clone()` called on a `ConnectionManager` binding (or `self.inner.conn`) at the top of an async fn to obtain a per-handler mutable handle; the original binding is not used for that request. Cypher fragment: `WHERE n.callee_last_segment = "clone" AND n.file =~ ".*store\\.rs|.*redis_io\\.rs|.*projector\\.rs"` (approximate — file-path filter as proxy for receiver type).

**Fence layer** — `legitimate — leave alone`

**Bounded-context owner** — the redis-rs adapter layer in orchestrator-dashboard and orchestrator-infra

---

## FSM transition newtype-field clone

**Doctrine** — Cloning String-backed newtypes (`NodeId`, `AgentId`, `RoleName`) while destructuring FSM match arms is a structural smell; fix by taking `BriefState`/`BriefEvent` by value in `handle()` so inner fields can be moved, or by interning the inner strings as `Arc<str>` so each clone is O(1).

**Why** — Approximately 50 sites perform heap-allocating String clones on every FSM transition, proportional to transition frequency. See `docs/clone-audit.md` Pattern 2.

**Recognition** — `.clone()` called on a String-backed newtype (`NodeId`, `AgentId`, `RoleName`) while destructuring a match arm whose scrutinee is a reference (`&BriefState` or `&BriefEvent`), in order to move the field into the returned new state struct. Cypher fragment: `WHERE n.callee_last_segment = "clone" AND n.file =~ ".*/lifecycle\\.rs" AND n.caller_qname =~ ".*::handle|.*::advance_walker"`.

**Fence layer** — `cypher:arch-ban-clone-fsm-newtype-field`

**Bounded-context owner** — the FSM driver in orchestrator-types::lifecycle

---

## Seed data RoleRef cascade clone

**Doctrine** — Repeatedly cloning `AgentRole` name and version fields to construct multiple `RoleRef` instances in a single seed function is a structural smell; introduce a `fn role_ref(role: &AgentRole) -> RoleRef` helper or intern `RoleName` as `Arc<str>`.

**Why** — 31 call sites in `seed.rs` clone the same role fields redundantly, making the clone cost invisible and the code noisy. See `docs/clone-audit.md` Pattern 3.

**Recognition** — `.clone()` called on an `AgentRole`'s `name` or `version` fields multiple times within a single seed-construction function to produce several `RoleRef { name: <role>.name.clone(), version: <role>.version }` instances for one `TeamTopology`. Cypher fragment: `WHERE n.callee_last_segment = "clone" AND n.file =~ ".*/seed\\.rs" AND n.caller_qname =~ ".*seed_m0"`.

**Fence layer** — `cypher:arch-ban-clone-seed-roleref`

**Bounded-context owner** — the seed construction layer in orchestrator-runtime::seed

---

## Pre-spawn task-capture clone cascade

**Doctrine** — Arc-typed shared-state bindings cloned before `tokio::spawn` must use `Arc::clone(&x)` style to make shared-ownership intent explicit; plain `Config` structs cloned per-brief must be wrapped in `Arc<Config>` so the per-iteration copy becomes O(1).

**Why** — The pre-spawn clone cluster mixes O(1) Arc clones with O(n) struct copies; the `Arc::clone` style makes the distinction visible at a glance, and the `Arc<Config>` structural fix eliminates the deep copy. See `docs/clone-audit.md` Pattern 4.

**Recognition** — a cluster of `.clone()` calls on shared-state bindings (`conn`, `signing_key`, `executor`, `cfg`, `brief.id`) immediately before a `tokio::spawn(async move { ... })` or a `.map(|_| async move { ... })` that captures them. Cypher fragment: `WHERE n.callee_last_segment = "clone" AND n.caller_qname =~ ".*daemon.*::run|.*spawner.*::run_agent"`.

**Fence layer** — `clippy:clone_on_ref_ptr` (Phase 2 for Arc fields) + `cypher:arch-ban-clone-config-per-brief` (Phase 3b structural, for the `Config` deep-copy sub-pattern)

**Bounded-context owner** — the daemon dispatch loop in orchestrator-runtime::daemon and the spawner in orchestrator-runtime::spawner

---

## Owned-value clone into error or constructor field

**Doctrine** — Cloning a local `String` or `BriefId` binding into an error struct or constructor when the original binding is dead after the `?` operator is a structural smell; use `ok_or_else(move || ...)` closures or change callee signatures to accept `&BriefId`/`&str` instead.

**Why** — Approximately 20 sites perform avoidable heap allocations at error-path construction; each clone is unnecessary because the binding is not used again. See `docs/clone-audit.md` Pattern 5.

**Recognition** — `.clone()` called on a local `String` (often the result of a `format!()`) or a `BriefId`/`RoleName` binding to move it into an error struct field or an owned-struct constructor, when the original binding is not used after the `?` or the construction expression. Cypher fragment: `WHERE n.callee_last_segment = "clone" AND (n.file =~ ".*/redis_io\\.rs" OR n.file =~ ".*/workspace\\.rs")`.

**Fence layer** — `cypher:arch-ban-clone-into-error-constructor`

**Bounded-context owner** — the infra I/O layer in orchestrator-infra::redis_io and the workspace/daemon layers in orchestrator-runtime::workspace and orchestrator-runtime::daemon

---

## Large struct full clone before in-place mutation

**Doctrine** — Deep-cloning an `AgentRole` (or a similarly large Config-style struct) to obtain a mutable owned copy for field-by-field mutation is a structural smell; fix by accepting `AgentRole` by value in merge functions, and by eliminating the no-op fast-path clone in `resolve_role_with_packs`.

**Why** — 5 sites deep-copy a large struct at function entry; callers already hold owned values and can move instead of clone. See `docs/clone-audit.md` Pattern 6.

**Recognition** — `.clone()` called on an `AgentRole` (or a similarly large Config-style struct) to obtain a mutable owned copy that is then mutated field-by-field and returned; the input reference is still needed for comparison after mutation. Cypher fragment: `WHERE n.callee_last_segment = "clone" AND n.caller_qname =~ ".*(merge_role_with_packs|augment_role_with_profile|resolve_role_with_packs)"`.

**Fence layer** — `cypher:arch-ban-clone-large-role-merge`

**Bounded-context owner** — the role-merge layer in orchestrator-types::role and orchestrator-runtime::spawner

---

## FSM error-path closure clone

**Doctrine** — Cloning `state` and `event` inside the `invalid` closure at the top of `handle()` to construct `InvalidTransition` is a structural smell; fix by taking `state: &BriefState` and `event: &BriefEvent` by value so the invalid path can move instead of clone, or by storing `Arc<BriefState>`/`Arc<BriefEvent>` so error-path clones are O(1).

**Why** — 4 sites eagerly set up clones for an error path that is only invoked on invalid/unreachable transitions; the clone cost is paid unconditionally at closure-construction time. See `docs/clone-audit.md` Pattern 7.

**Recognition** — `state.clone()` and `event.clone()` captured by a closure `let invalid = || Err(Box::new(InvalidTransition { from: state.clone(), event: event.clone() }))` that is defined at the top of `handle()` and only invoked on unreachable/invalid transition branches. Both clones happen inside a `FnMut` closure that borrows the outer `&BriefState` and `&BriefEvent` references. Cypher fragment: `WHERE n.callee_last_segment = "clone" AND n.caller_qname =~ ".*::handle$" AND n.file =~ ".*/lifecycle\\.rs" AND n.line < 380`.

**Fence layer** — `cypher:arch-ban-clone-fsm-err-path`

**Bounded-context owner** — the FSM transition driver in orchestrator-types::lifecycle
