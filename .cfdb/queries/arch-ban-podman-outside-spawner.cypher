// arch-ban-podman-outside-spawner.cypher — ban the literal `"podman"`
// in production source outside the substrate's documented file set, so
// that arbitrary application code cannot invoke the container runtime
// directly (`tokio::process::Command::new("podman")`, etc.) and bypass
// the substrate's ownership of container lifecycle.
//
// Spec source: `specs/concepts/spawner.md` § `#### Operational invariants
// (not enforced by graph-specs)` — the substrate owns the
// container-lifecycle responsibility (best-effort kill semantics, label
// filter, canonical name shape). The substrate's ownership of `podman`
// as a process is implicit in those invariants: every podman invocation
// in production source belongs to a substrate role, not to application
// code reaching around it.
//
// Rationale (substrate): the substrate owns container lifecycle —
// spawn, label, kill, reap. Arbitrary application code reaching into
// `podman` directly would bypass the substrate's invariants: the kill
// semantics (best-effort SIGTERM then SIGKILL on a bounded grace
// window), the label filter (`agentry.brief=<brief_id>` as the only
// reaper-visible handle on a brief's containers), and the canonical
// name shape (`agentry-{agent_id}`, single source of truth in
// `PodmanSpawner::container_name`). Container-runtime selection must
// also be routable through one place: a future swap to docker / lxc /
// etc. should not fan out across the application as a string-replace
// across dozens of callsites.
//
// cfdb-schema constraint: cfdb's `:CallSite` model captures the method
// name only (`callee_path = "new"`) without receiver-type qualification.
// Matching `tokio::process::Command::new` directly via call-graph
// traversal would also catch `String::new`, `Vec::new`, and every other
// `T::new` in the workspace — intractable. The `:Literal` proxy on the
// exact value `"podman"` is the tractable mechanism: every
// `Command::new("podman")` (and every `["podman", ...]` argv array, and
// every shell-string containing the bare token) emits a `syn::Lit::Str`
// node with value `"podman"`, which is what this rule matches.
//
// Mechanism: RFC-041 `:Literal` exact-equality match on the value
// `"podman"` in production scope (`is_test = false`), exempting the
// nine files listed below.
//
// Substrate exemption list (seven files — production code that invokes
// podman as part of its substrate role; the literal occurrences in
// these files ARE the substrate's exercise of its container-lifecycle
// responsibility, not violations of it):
//
// - `crates/orchestrator-runtime/src/spawner.rs` — Canonical adapter.
//   The substrate's `PodmanSpawner` is the single source of truth for
//   `podman run`, `podman kill`, and the canonical name + label shape.
// - `crates/orchestrator-runtime/src/cli_abort.rs` — Operator abort
//   path. Operator-driven `agentry abort <brief>` resolves containers
//   by label filter and invokes `podman kill` on them.
// - `crates/orchestrator-runtime/src/reaper_redis.rs` — Wall-clock
//   reaper kill. The reaper enumerates over-budget briefs by Redis
//   state and invokes `podman kill` on their containers.
// - `crates/orchestrator-runtime/src/daemon_resume.rs` — `container_alive`
//   probe. Daemon boot classifies resumable vs orphan briefs by
//   probing `podman ps --filter` for the canonical name.
// - `crates/orchestrator-runtime/src/watchdog.rs` — `kill_container`.
//   The watchdog kills an over-budget container via `podman kill`
//   when its wall-clock budget is exceeded.
// - `crates/orchestrator-runtime/src/bin/orchestrator.rs` — CLI
//   inspection. Operator-facing `orchestrator` subcommands shell out
//   to `podman ps --filter` for inspection / debugging.
// - `crates/orchestrator-infra/src/runtime_registry.rs` — `kill()`
//   wrapper. The substrate's runtime-registry `kill()` wrapper called
//   by the reaper / abort path indirects through here.
//
// UX-label exemption (one file — separate doctrine from substrate):
// `crates/orchestrator-dashboard/src/routes/views.rs:1029` carries the
// literal `"podman"` as a form schema value: an `<option value="podman">`
// inside the substrate-class picker on the dashboard's role-creation
// form. The operator picks one of `podman` / `docker` / `lxc` / `ssh`
// / `vm` to label a new role's substrate class. This is NOT a process
// invocation; the dashboard does not `Command::new("podman")` anywhere.
// cfdb captures the literal because it appears as a `syn::Lit::Str`
// inside the templated HTML output. The exemption is honest
// acknowledgement that the literal is a structural false positive for
// the substrate-call ban — the file's role here is "UX surface for
// labeling substrate class," distinct from the substrate doctrine
// itself and exempted on its own rationale.
//
// Provisioning-substrate exemption (four files — the provisioning bounded
// context's podman-surface owners):
// `crates/provisioning-podman/src/network_probe.rs` is the isolated
// podman-invoking core of the N1 inter-container DNS verify check AND the
// network reconcile (`podman network exists` / `create`, `podman run --rm
// --network … getent hosts`);
// `crates/provisioning-podman/src/image_probe.rs` is the isolated
// podman-invoking core of the I1 / I2 image verify checks
// (`podman image inspect --format {{.Digest}}`, `podman run --rm <image>
// <tool> --version`); `crates/provisioning-podman/src/baker.rs` is the
// isolated podman-invoking core of the Image-layer bake (`podman build`,
// the only build literal in the adapter — its smoke + digest reads delegate
// to `image_probe.rs`); `crates/provisioning-podman/src/container.rs` is the
// isolated podman-invoking core of the substrate service-container reconcile
// (`podman container exists` / `start`, `podman run -d` for Meili and the
// redis trio), composed by the `PodmanProvisioner`. `provisioning-podman` IS
// "the local-podman-substrate adapter"
// (RFC-provisioning-bounded-context.md §3.2), and §7 folds the spawner
// tree into it in Phase 2 — so it is a substrate component that owns the
// podman surface for the provisioning context, exactly as `spawner.rs`
// owns it for the daemon today. Each literal is isolated to its own surface
// file (mirroring `spawner.rs`'s isolation) so the rest of the adapter
// carries no podman process literal. The verify probes spawn only ephemeral
// `--rm` containers / read-only inspects; the `container.rs` reconcile does
// manage long-lived SUBSTRATE-service containers (Meili, redis) — but those
// are unlabelled substrate plumbing reconciled at bootstrap / redeploy,
// distinct from the brief-labelled, reaper-governed AGENT-container lifecycle
// the daemon-side invariants govern. This is a STRUCTURAL ownership
// declaration deriving from the ratified RFC, not allowlist accretion against
// pre-existing violations.
//
// Doctrine note: this is a STRUCTURAL exemption (substrate ownership +
// UX-label declaration), not a baseline / allowlist / ratchet against
// existing violations. The seven substrate files are a structural
// declaration of who owns the podman process surface; the dashboard
// file is a structural declaration that the substrate-class picker's
// option labels are intentionally string-valued. The rule's purpose is
// to prevent NEW non-substrate production files from invoking podman
// as a process. NEW UX surfaces that need to expose `podman` as a
// label option should be triaged at PR-review time: the right
// long-term direction is to refine the rule's scope (e.g., narrow by
// call-site context once cfdb supports receiver-type qualification on
// `:CallSite`, so the ban can target `Command::new("podman")` directly
// instead of the literal proxy), not allowlist accretion.
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   None. Verified zero violations on `origin/develop` tip 29ee45e
//   with the eight-file exemption applied (12 substrate literals
//   across seven files + 1 UX-label literal in the dashboard, all
//   exempted by file regex).
//
// Companion-trigger surface: a violation of this rule is itself the
// negative test — adding `Command::new("podman")` (or any other
// production literal `"podman"`) to any file outside the eight-file
// exemption set would emit a `:Literal` row matching the
// equality + `is_test = false` filter + the file-not-exempted filters.
//
// Sibling fence rules from `spawner.md`'s Fence-rule roadmap
// (separate PRs):
// - `arch-ban-inline-container-name.cypher` — bans inline
//   `format!("agentry-{...}")` outside `PodmanSpawner::container_name`
//   (landed in #670, on develop).
// - `arch-ban-inline-brief-label.cypher` — bans inline
//   `format!("agentry.brief={...}")` outside `PodmanSpawner::run_agent`
//   (queued as #671).
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-podman-outside-spawner.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value = 'podman'
  AND l.is_test = false
  AND NOT l.file =~ '.*orchestrator-runtime/src/spawner(/[^/]+)?\\.rs$'
  AND NOT l.file =~ '.*orchestrator-runtime/src/cli_abort\\.rs$'
  AND NOT l.file =~ '.*orchestrator-runtime/src/reaper_redis\\.rs$'
  AND NOT l.file =~ '.*orchestrator-runtime/src/daemon_resume\\.rs$'
  AND NOT l.file =~ '.*orchestrator-runtime/src/watchdog\\.rs$'
  AND NOT l.file =~ '.*orchestrator-runtime/src/bin/orchestrator\\.rs$'
  AND NOT l.file =~ '.*orchestrator-infra/src/runtime_registry\\.rs$'
  AND NOT l.file =~ '.*orchestrator-dashboard/src/routes/views\\.rs$'
  AND NOT l.file =~ '.*provisioning-podman/src/network_probe\\.rs$'
  AND NOT l.file =~ '.*provisioning-podman/src/image_probe\\.rs$'
  AND NOT l.file =~ '.*provisioning-podman/src/baker\\.rs$'
  AND NOT l.file =~ '.*provisioning-podman/src/container\\.rs$'
RETURN l.file, l.line, l.col
