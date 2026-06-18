// arch-ban-nonpodman-runtime-literal.cypher — ban the literal name of any
// container/orchestration runtime OTHER than podman in production source,
// outside the adapter/UX surface that legitimately owns it.
//
// Operator directive (2026-06-18, verbatim): "podman is today implem.
// Tomorrow maybe Nomad or Docker-swarm or k3s or whatever ECS or proxmox
// lxcs. I DONT WANT a 'podman' hard-coded default." The corollary the
// directive makes explicit: podman is NOT special. A codebase that confines
// only `"podman"` but lets `"docker"` / `"nomad"` / `"k3s"` be hardcoded
// would still grow a runtime default — just a different brand. This fence
// closes that asymmetry so the declarative / engine layer names NO concrete
// runtime of ANY brand, and a future swap to a second backend stays a DATA
// change (a new `provisioning-<runtime>` adapter behind the `WorkloadBackend`
// / `Executor` port), never a string-replace fanned across the application.
//
// Companion to `arch-ban-podman-outside-spawner.cypher`. The two are DISJOINT
// by token set — that fence owns `"podman"` (the runtime that exists today,
// with the substrate's process-invocation exemptions); this one owns every
// OTHER runtime name. Together they state one rule: no container-runtime
// literal of any brand outside the adapter surface. Disjoint tokens => no
// overlap, no split-brain; each literal is matched by exactly one fence.
//
// Doctrine source: `specs/concepts/provisioning.md ## Workload`
// ("orchestrator-agnostic declared unit") and `## SubstrateClass` (Podman /
// Docker / LXC / SSH / VM "picked per role — today only the Podman path
// exists"); `specs/concepts/spawner.md ## Executor` ("the backend-neutral
// PORT"). The declared desired state and the ports name no runtime; the
// runtime token is the adapter's alone.
//
// cfdb-schema constraint (same as the podman fence): cfdb's `:CallSite`
// models the callee name only (`callee_path = "new"`) with no receiver-type
// qualification, so a call-graph match on `Command::new` is intractable
// (it also catches `String::new`, `Vec::new`, ...). The `:Literal` proxy on
// the exact runtime token is the tractable mechanism: a `Command::new("nomad")`
// / argv `["k3s", ...]` / shell string emits a `syn::Lit::Str` node whose
// value is the bare token, which is what this rule matches. Anchored
// alternation on the whole literal value (`^docker$`, not a substring) so a
// literal like "specs" cannot match "ecs".
//
// Token set: the container/orchestration runtimes the operator named plus
// their near neighbours — docker, nomad, k3s, kubernetes, swarm, ecs,
// proxmox, lxc, containerd. (NOT `ssh` / `vm`: those `SubstrateClass`
// variants are not container runtimes and their three-/two-letter tokens
// false-positive across unrelated code.)
//
// No exemptions. Unlike the podman fence, this rule needs none today: there
// is no standalone `:Literal` for any non-podman runtime in production source.
// The dashboard substrate-class picker (`orchestrator-dashboard/.../views.rs`)
// renders `<option value="docker">docker</option>` etc., but cfdb captures the
// whole templated `<option ...>` line as ONE `:Literal` whose value is that
// entire HTML string — so the bare token "docker" / "lxc" appears only as a
// SUBSTRING, which the anchored value-regex (`^docker$`) deliberately does not
// match. (The podman fence exempts views.rs because a standalone `"podman"`
// :Literal does exist elsewhere in that file's render path; no equivalent
// standalone non-podman literal exists.) Adding an exemption for a file that
// produces zero matches would be allowlist accretion — forbidden — so there is
// none.
//
// When a real second backend lands, its adapter crate
// (`provisioning-nomad/src/`, `provisioning-k3s/src/`, ...) that legitimately
// invokes its runtime joins the exemption set in the SAME PR that adds the
// adapter — a structural ownership declaration mirroring the podman fence's
// adapter exemptions, never an allowlist against pre-existing violations.
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   None. Zero violations on the develop tip with no exemptions (see .proofs
//   sibling). Mechanism proven non-vacuous: the identical anchored regex on
//   `^podman$` matches the same 28 :Literal nodes as exact `= 'podman'`.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-nonpodman-runtime-literal.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value =~ '^(docker|nomad|k3s|kubernetes|swarm|ecs|proxmox|lxc|containerd)$'
  AND l.is_test = false
RETURN l.file, l.line, l.col
