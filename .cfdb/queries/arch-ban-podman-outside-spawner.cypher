// arch-ban-podman-outside-spawner.cypher — the `"podman"` process literal may
// appear in production source ONLY on the podman-ADAPTER surface: the
// `provisioning-podman` crate (the local-podman substrate + agent-container
// adapter) and the daemon's legacy spawn adapter (`spawner*`, pending its
// relocation into `provisioning-podman`). Every other production file names a
// PORT, never the runtime — so a future `NomadExecutor` / `K3sExecutor` is a
// drop-in sibling and the daemon stays runtime-agnostic.
//
// (The rule name is historical: `spawner.rs` was the original single podman home.
// The adapter surface has since grown to the `provisioning-podman` crate; the
// spawner exemption is the remaining transitional one, retired when the spawn
// argv+exec moves behind the crate boundary — the §722 S3 keystone slice.)
//
// Doctrine: podman is ONE `Executor` adapter selected from `substrate_class` at the
// composition root, never named above the adapter boundary
// (`feedback_no_hardcoded_podman_default`; the enforced contract is
// `specs/concepts/provisioning.md ## SubstrateClass`). The seam is the `Executor`
// port plus the reaper ports (`brief_lifecycle.md ## ReaperSink` /
// `## ContainerLiveness`, `BriefInventory`): RFC-orchestration-substrate §0
// ("execution lives entirely behind one boundary: the Executor port"), §5
// ("execution detail lives ONLY in the adapter"), §6 ("direct podman coupling in
// the daemon is deleted as adapters absorb it"). RFC #722 R5's companion
// `arch-ban-execution-tokens-outside-executor` fences the execution-token
// IDENTIFIERS; THIS rule fences the `"podman"` program LITERAL.
//
// What this fence enforces is literal-containment: no `podman` program literal
// outside the adapter surface. The OPERATIONAL per-brief lifecycle — reap,
// liveness, boot reattach, operator abort — was migrated behind the adapter in the
// landing PR: the daemon (`reaper_redis`, `daemon_resume`, `bin/orchestrator`, the
// `executor::localpodman` abort, the dashboard `post_kill`) now calls the
// `execution-podman` agent-lifecycle primitives (`check_container_running` /
// `reap_brief_containers` / `terminate_container` / `stop_all_brief_containers`,
// `agent_lifecycle.rs`) and holds NO podman literal; `orchestrator-infra`'s
// `runtime_registry::kill` collapsed to the sync `registered_container_name`
// lookup (infra names no runtime). Their former exemptions are DROPPED here — a
// shrink toward zero, never a baseline.
//
// Exemptions (STRUCTURAL ownership, not an allowlist against pre-existing
// violations):
// - `provisioning-podman/src/` — the local-podman SUBSTRATE adapter crate: the
//   substrate service surface (`container.rs`) and the verify probes
//   (`network_probe.rs` / `image_probe.rs` / `baker.rs`). It carries no
//   daemon-crate dependency (the back-dep fence in `scripts/arch-check.sh`).
// - `execution-podman/src/` — the EXECUTION-context adapter crate: the per-brief
//   agent-container OPERATIONAL surface (`agent_lifecycle.rs`) and the declared
//   `ContainerSpec` → `podman run` argv realisation (`workload.rs`). Split from
//   `provisioning-podman` by reason-to-change (per-brief spawn/teardown vs
//   substrate-converge), not by the shared `podman` mechanism (§10 D-1). The
//   `LocalPodmanExecutor` + `spawner/*` tree fold in here next (D1b).
// - `orchestrator-runtime/src/spawner(/<file>)?.rs` — the daemon's legacy spawn
//   adapter (`PodmanSpawner`): the single source of truth for `podman run` and the
//   canonical name/label shape. TRANSITIONAL — relocates into `provisioning-podman`
//   at the §722 S3 keystone, when this exemption retires.
// - `orchestrator-dashboard/src/routes/views.rs` — a STRUCTURAL false positive: the
//   substrate-class picker renders `<option value="podman">` (a form value, not a
//   process call). The dashboard `Command::new`s podman NOWHERE.
//
// cfdb mechanism: cfdb models `:Literal` nodes for `syn::Lit::Str`. The rule matches
// the EXACT value `'podman'` (the program name in `Command::new("podman")` / a
// `["podman", …]` argv), production scope only. Exact, not substring — so log
// strings ("podman ps failed"), doc comments, `#[error("podman: …")]`, and
// identifiers (`PodmanSpawner`, `SubstrateClass::Podman`) are never flagged, which
// is why no allowlist is needed where the literal does not actually occur.
//
// Pre-landing fix list (in the landing PR): the operational daemon-op podman sites
// migrated to the `provisioning-podman` agent-lifecycle primitives; the
// `cli_abort` / `reaper_redis` / `daemon_resume` / `watchdog` / `bin/orchestrator` /
// `runtime_registry` exemptions DROPPED; the four `provisioning-podman/src/*.rs`
// file exemptions folded into the crate-directory exemption. Verified zero
// violations on the post-migration tree.
//
// Sibling fences: `arch-ban-execution-tokens-outside-executor.cypher` (RFC #722 R5
// — the token-identifier ban with the `executor::*` carve-out);
// `arch-ban-nonpodman-runtime-literal.cypher` (every OTHER runtime brand);
// `arch-ban-inline-brief-label.cypher` (the `agentry.brief=<id>` label shape
// single-sited in the spawner — the operational adapter receives the pre-formed
// label, never reconstructs the `agentry.brief=` form).
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-podman-outside-spawner.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value = 'podman'
  AND l.is_test = false
  AND NOT l.file =~ '.*/provisioning-podman/src/.*'
  AND NOT l.file =~ '.*/execution-podman/src/.*'
  AND NOT l.file =~ '.*orchestrator-runtime/src/spawner(/[^/]+)?\\.rs$'
  AND NOT l.file =~ '.*orchestrator-dashboard/src/routes/views\\.rs$'
RETURN l.file, l.line, l.col, l.value
