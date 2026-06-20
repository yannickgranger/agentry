//! AgentRole — container specification for one kind of agent.
//!
//! Lives at `agentry:role:{name}:v{version}`. Typed, edited via dashboard forms.
//! Describes: what model, what tools, what binaries, what prompt.

pub use provisioning_model::{ImageRef, MountSpec, PackageManager};
// The declared per-brief member carrier — the canonical declared-container form
// (`provisioning.md ## ContainerSpec`, the `from_declared` input). Referenced only as
// the element type of `AgentRole.members`; a private `use` keeps it out of this crate's
// public surface so the nested, heading-less carrier mints no graph-specs concept here.
use provisioning_model::workload::DeclaredContainerSpec;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Role name. Lowercase, hyphens only: `coder-rust`, `archaeologist`, `shipper`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct RoleName(pub String);

impl fmt::Display for RoleName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A version-pinned reference to a role: `(name, version)`. The team topology
/// pins each role to a specific version so that a topology committed today
/// keeps resolving to the exact role specs it was authored against — even as
/// new role versions are registered.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoleRef {
    pub name: RoleName,
    pub version: u32,
}

/// What tools the agent is permitted to call. Names are stable symbolic ids;
/// the container runner maps them to actual binaries / MCP methods.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct ToolAllowlist(pub Vec<String>);

impl ToolAllowlist {
    #[must_use]
    pub fn contains(&self, tool: &str) -> bool {
        self.0.iter().any(|t| t == tool)
    }
}

/// Pattern strings handed to `claude --allowedTools` at agent spawn time. The
/// grammar is open-ended (`Bash(cargo fmt:*)`, `Read`, `Edit(*.rs)`) and
/// matches what the Claude CLI accepts directly — no symbolic translation.
///
/// Distinct value domain from [`ToolAllowlist`]:
/// - [`AllowedTools`] fences the Claude process *pre-spawn* by being passed
///   through to `claude --allowedTools`, so violations never reach the
///   daemon at all.
/// - [`ToolAllowlist`] carries exact-match symbolic names (`bash`, `read`,
///   `edit`) that the daemon's permit broker checks *post-hoc* against
///   `EventKind::ToolCall` events (see `permits/src/lib.rs`).
///
/// The two are intentionally NOT auto-synchronized — they enforce at
/// different layers with different grammars.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct AllowedTools(pub Vec<String>);

/// MCP server launch-contract declaration on a role. Each entry describes one
/// MCP server the claude process connects to — either a local **stdio
/// subprocess** (`command` set) or a **remote HTTP server** (`url` set). The
/// two forms are mutually exclusive; [`validate_mcp_server`] enforces the
/// `url xor command` rule after deserialization.
///
/// Bounded-context owner: `specs/concepts/registry.md ## McpServer`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct McpServer {
    /// Symbolic name: `ra-query`, `mcp-forge`, etc.
    pub name: String,
    /// Container-side absolute path to the MCP server executable. Required for
    /// the **stdio** form; absent for the remote form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Argument vector handed to the subprocess after `command`. Defaults to
    /// empty. Stdio form only.
    #[serde(default)]
    pub args: Vec<String>,
    /// Per-server environment variables passed to the subprocess only —
    /// not visible to the role's own claude process. `BTreeMap` ensures
    /// deterministic JSON serialization. Stdio form only.
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    /// When set, the entry is a **remote** HTTP MCP server reached over the
    /// network (e.g. `http://<sidecar>:PORT/mcp`). Mutually exclusive with
    /// `command`. Absent for stdio entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When `true`, renders the claude `alwaysLoad` flag so the server's tools
    /// register at session start rather than deferring behind tool-search.
    /// Remote form only; absent when not needed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_load: Option<bool>,
}

/// Enforce the `url xor command` rule for a single [`McpServer`] entry.
///
/// Returns `Err` when the entry carries both `command` and `url`, or neither.
/// Called post-deserialization so serde field-level checks remain simple and
/// role load paths reject malformed entries before they are persisted or
/// dispatched (registry.md ## McpServer, `url xor command` rule).
pub fn validate_mcp_server(s: &McpServer) -> Result<(), String> {
    match (&s.command, &s.url) {
        (Some(_), None) | (None, Some(_)) => Ok(()),
        (Some(_), Some(_)) => Err(format!(
            "mcp server '{}': 'command' and 'url' are mutually exclusive",
            s.name
        )),
        (None, None) => Err(format!(
            "mcp server '{}': exactly one of 'command' (stdio) or 'url' (remote) must be set",
            s.name
        )),
    }
}

/// Declaration that a role wants the brief's workspace bind-mounted into its
/// container. The host path is allocated by the daemon at brief dispatch; the
/// role only names the container-side mount point.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceMount {
    /// Absolute container path where the brief's workspace appears, e.g. `/workspace`.
    pub container_path: String,
    /// If `true`, the mount is read-only (`:ro`). Defaults to `false`.
    #[serde(default)]
    pub readonly: bool,
}

/// Permission scopes — narrowed further at spawn time by brief/team overrides.
/// Each entry is a symbolic scope string: `fs:read:/workspace/**`, `net:deny:*`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct PermitScope(pub Vec<String>);

/// How a role maps to its profile section (RFC-declarative-workloads §11.3) — the
/// declared replacement for the `coder-` / `reviewer-` name-prefix match at profile
/// augmentation. `Coder` and `Reviewer` select the matching `ProfileRoleSection`;
/// `Other` is every role outside those two families (no augmentation). A rich enum,
/// never a name-prefix string — the role declares its class as data rather than the
/// selector inferring it from the name. Defaults to `Other`. See
/// `registry.md ## ProfileClass` and the selection behaviour in
/// `profile.md ## ProfileRoleSection`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ProfileClass {
    /// The coder family — selects `profile.coder` at augmentation.
    Coder,
    /// The reviewer family — selects `profile.reviewer` at augmentation.
    Reviewer,
    /// Every other role — no profile augmentation. The default.
    #[default]
    Other,
}

impl ProfileClass {
    /// True iff this is `Other` (the default) — used to skip serialising the field
    /// for roles outside the coder / reviewer families.
    #[must_use]
    pub fn is_other(&self) -> bool {
        matches!(self, ProfileClass::Other)
    }
}

/// An agent role — the full specification for one kind of agent container.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentRole {
    pub name: RoleName,
    /// Monotonic version; bump on every save.
    pub version: u32,
    /// How this role maps to its profile section — the declared replacement for the
    /// `coder-` / `reviewer-` name-prefix match at profile augmentation. Defaults to
    /// `Other` (no augmentation); omitted from the wire form when `Other`.
    #[serde(default, skip_serializing_if = "ProfileClass::is_other")]
    pub profile_class: ProfileClass,
    /// Which LLM this role uses (symbolic): `claude-opus-4-7`, `grok-4`, `gemini-2-flash`, etc.
    /// May be `None` for non-LLM roles (scripts, data-producers).
    pub model: Option<String>,
    /// System prompt (inline). Can reference a file as `@file://path` — resolver elsewhere.
    pub system_prompt: Option<String>,
    /// Container image to spawn. Either a stock public image
    /// (`alpine:3.21`, `debian:bookworm-slim`) with an `entrypoint_script`
    /// provisioned at spawn, or a pre-built image embedding its own entrypoint
    /// (legacy path — left supported for roles that genuinely need baking).
    ///
    /// An [`ImageRef`] — the image name plus an optional pinned content digest.
    /// Keeps its bare-string JSON wire form: a digest-absent reference
    /// serialises to / deserialises from the plain image string, so existing
    /// seed and persisted role records round-trip unchanged.
    pub image: ImageRef,
    /// Package manager to use when installing `binaries` at spawn.
    pub package_manager: PackageManager,
    /// Inline entrypoint script (bash). The spawner delivers it to the
    /// container via the `AGENTRY_SCRIPT` env var, installs `binaries` via
    /// `package_manager`, then execs it. Required — every role ships its
    /// own script.
    pub entrypoint_script: String,
    /// Optional post-worker script. When set, the spawner exports it as
    /// `AGENTRY_EXITPOINT` and the container's bootstrap execs it ONLY if
    /// the entrypoint returned 0. Used for role-local gates (e.g. a
    /// project-specific lint pass, a `cargo fmt --check` baseline) that
    /// run AFTER the worker (claude -p, cargo test) and BEFORE the
    /// terminal verdict event. Findings emitted from the exitpoint
    /// accumulate into the role's Verdict. `None` means the entrypoint
    /// is solely responsible for emitting `done`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exitpoint_script: Option<String>,
    /// Package names to install at spawn via `package_manager`. The spawner
    /// adds a baseline (`bash ca-certificates coreutils jq`) plus these
    /// role-specific extras (e.g. `["git", "curl"]`) — UNLESS the role is
    /// [`prebaked`](Self::prebaked), in which case nothing is installed at
    /// spawn (the baked image already carries them). For a `prebaked` role this
    /// list documents what the image-class MUST bake.
    #[serde(default)]
    pub binaries: Vec<String>,
    /// MCP servers to mount.
    #[serde(default)]
    pub mcp_servers: Vec<McpServer>,
    /// Declared per-brief sidecar containers — the containers co-scheduled with
    /// this role's agent declares for its `Batch` workload, **beyond its own primary
    /// container** (RFC-uniform-workload-members §2). Each entry is a declared
    /// container (`provisioning.md ## ContainerSpec`, carried in its declared
    /// `from_declared` input form): a name, an image, a command, declared env (literal
    /// or render-resolved), volume mounts by name, ports, readiness probes, and an
    /// optional resource request. The ra-query container is the first such member: a
    /// `Batch` is "the coder (the primary) + its ra-query member". The render seam
    /// assembles the full uniform member list as `[primary] ++ members`; there is no
    /// `sidecar` member-kind — a non-primary member is just a member that is not the
    /// one the daemon talks to.
    ///
    /// **Distinct from `mcp_servers`.** A remote (`url`-form) `McpServer` points the
    /// agent's claude process *at* a member's MCP endpoint; this field declares the
    /// *container that serves it* — name, image, mount, command, probe — which an
    /// `McpServer` cannot host. The two coexist: the role names both the endpoint it
    /// connects to and the container that backs it.
    ///
    /// The render seam (RFC §6) substitutes these declared containers into the
    /// per-brief `Batch` workload, binding brief params; this field is the declared
    /// input it reads. `#[serde(default, alias = "sidecars", skip_serializing_if =
    /// "Vec::is_empty")]` is additive and wire-compatible — the `sidecars` alias reads
    /// role JSON predating the rename, role JSON predating the field deserializes to
    /// `[]`, and roles with no non-primary member omit it from the wire form.
    #[serde(default, alias = "sidecars", skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<DeclaredContainerSpec>,
    /// Whitelist of tool names the agent may call.
    #[serde(default)]
    pub tool_allowlist: ToolAllowlist,
    /// Pattern strings handed to `claude --allowedTools` at agent spawn time.
    /// Distinct value domain from `tool_allowlist` and intentionally NOT
    /// auto-synchronized — see [`AllowedTools`] docs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<AllowedTools>,
    /// Base permit scope — narrowed further per brief.
    #[serde(default)]
    pub permit_scope: PermitScope,
    /// Environment-variable names to pass through from orchestratord's env
    /// to the spawned container (e.g. `["XAI_API_KEY"]`). Values are NEVER
    /// stored in the role; the orchestrator reads them from its own env at
    /// spawn time. Missing vars are silently skipped (broker logs a warning).
    #[serde(default)]
    pub passthru_env: Vec<String>,
    /// Host→container bind mounts. Used by Claude-Max agents to bring in the
    /// `claude` binary and credentials file without baking them into an image.
    #[serde(default)]
    pub mounts: Vec<MountSpec>,
    /// Whether this role needs the brief's per-brief workspace mounted.
    /// When `Some`, the daemon allocates a host dir per brief and bind-mounts
    /// it at the declared container path. `None` means the role runs without
    /// a brief workspace (echo/naughty/speaker/listener etc.).
    #[serde(default)]
    pub workspace_mount: Option<WorkspaceMount>,
    /// Wire the container to the agentry-scoped sccache-redis cache. The
    /// spawner auto-installs `sccache` via `package_manager`, sets
    /// `RUSTC_WRAPPER`, and points `SCCACHE_REDIS_ENDPOINT` at
    /// `redis://agentry-sccache-redis:6379` on the `agentry-net` podman
    /// network. Roles that never compile Rust leave this `false` (default).
    #[serde(default)]
    pub sccache: bool,
    /// Whether this role runs on a **prebaked image-class** (RFC §5
    /// zero-spawn-install) that already embeds the baseline tools plus this
    /// role's `binaries`. When `true`, the spawner SKIPS the spawn-time
    /// package install entirely — the container brings up the baked image and
    /// customises with code only — so a prebaked role MUST reference a baked
    /// image-class (`localhost/agentry-agent` / `localhost/agentry-toolchain`,
    /// declared in `provisioning/agentry.substrate.json`) whose baked
    /// `packages` cover its `binaries`. Stock-image roles (alpine/debian/rust)
    /// leave this `false` (default) and install at spawn as before — the
    /// transitional split the install-path drop removes once every class is
    /// baked. `extra_bootstrap` still runs (it is code customisation, not a
    /// package install).
    #[serde(default)]
    pub prebaked: bool,
    /// Optional daemon-evaluated spawn gate. When `Some` and the
    /// `RolePrecondition` is unsatisfied against `Brief.payload` at
    /// ready-set time, the daemon synthesizes a `RoleDone(Shipped)`
    /// event with `cause: precondition_unsatisfied` and elides the
    /// spawn entirely — saving the ~25 s per-container start cost for
    /// roles whose runtime would have degraded to shipped anyway
    /// (e.g. ac-verifier when `acceptance_criteria` is absent). Issue #1000.
    /// See `specs/concepts/registry.md ## RolePrecondition`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precondition: Option<crate::RolePrecondition>,
    /// Extra shell commands executed as part of the container's bootstrap
    /// sequence, one per entry, appended AFTER the package-manager install
    /// and BEFORE the role's entrypoint script. Typical use:
    /// `rustup component add rustfmt clippy` for rust-based roles. Empty =
    /// no extras.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_bootstrap: Vec<String>,
    /// Names of tool packs this role consumes. Resolved at spawn time:
    /// each pack is fetched from Redis (agentry:tool_pack:<name>:<version>)
    /// and merged into the role's effective config — binaries appended,
    /// allowed_tools appended, system_prompt fragment concatenated,
    /// container_bootstrap lines prepended to entrypoint_script.
    ///
    /// Pack version resolution is deferred for now: the daemon fetches
    /// the latest seeded version of each pack name. Profile-driven roles
    /// in slice I/2 will pin (name, version) pairs explicitly. The list
    /// stays Vec<String> for this slice.
    ///
    /// Defaults to empty (no packs) so roles that pre-date this field
    /// continue working with no behavior change.
    #[serde(default)]
    pub tool_packs: Vec<String>,
    /// Declarative trigger for the coder two-pass recon lifecycle. When
    /// `true` the executor runs a `:ro` recon pass before the `:rw` write
    /// pass within a single dispatch; when `false` (or absent) the executor
    /// runs the single write pass unchanged. `#[serde(default)]` keeps
    /// `deny_unknown_fields` backward-compatible — pre-existing role records
    /// without the field deserialize to `false`.
    #[serde(default)]
    pub recon_phase: bool,
    /// Per-role redis endpoint override. When `Some`, the spawner injects
    /// `AGENTRY_REDIS__URL=<url>` into the container DIRECTLY — bypassing the
    /// loopback-rewrite-to-state path used by `passthru_env`. The two paths
    /// are mutually exclusive on `AGENTRY_REDIS__URL`: when this field is set,
    /// any `"AGENTRY_REDIS__URL"` entry in `passthru_env` is skipped so the
    /// container receives exactly one `AGENTRY_REDIS__URL` value (the override).
    ///
    /// Use case: `reviewer-mechanical-agentry` points this at
    /// `redis://agentry-test-redis:6379` so `cargo test` runs its real-infra
    /// tests against the dedicated isolated test redis — never the state redis.
    ///
    /// `None` (default) means the role reaches redis only via the standard
    /// `passthru_env: ["AGENTRY_REDIS__URL"]` path (rewritten to
    /// `agentry-dev-redis:6379` for loopback addresses).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_redis_url: Option<String>,
    /// Anchor kinds this role verifies. The intake anchor-coverage gate reads
    /// this field to ensure every required anchor kind in a dispatched brief is
    /// covered by at least one topology role — without naming any concrete role.
    /// Retiring or swapping a verifier is a pure data edit: shift the value to
    /// another role's JSON and `just reseed`; the core never recompiles.
    /// `#[serde(default, skip_serializing_if = "Vec::is_empty")]` keeps existing
    /// role JSON (predating this field) deserializing as `[]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verified_anchor_kinds: Vec<crate::contract::AnchorKind>,
}

/// A composable bundle of role configuration. A `ToolPack` contributes
/// binaries, allowed-tools allowlist additions, an optional system-prompt
/// fragment, and optional bootstrap script lines to a consuming
/// [`AgentRole`] at spawn time. Multiple roles can reference the same pack,
/// and a role can reference multiple packs.
///
/// # Merge semantics
///
/// Pack contributions APPEND to the consuming role's existing fields; they
/// never replace.
///
/// - `binaries` are appended to `AgentRole.binaries` (deduplicated by the
///   merge logic in slice I/1c) and installed at spawn via the consuming
///   role's `package_manager`.
/// - `allowed_tools_added` entries are appended to the consuming role's
///   `allowed_tools` (e.g. `Bash(cargo:*)`, `Read`, `Bash(cfdb:*)`).
/// - `system_prompt_fragment`, when present, is concatenated to
///   `AgentRole.system_prompt` separated by two newlines.
/// - `container_bootstrap` entries are PREPENDED to the role's
///   `entrypoint_script`; useful for `rustup-init`, `cargo install`, or
///   `PATH` setup that must run before the role's main work.
///
/// Packs are seeded into Redis under
/// `agentry:tool_pack:<name>:<version>` in slice I/1b and merged into the
/// effective role config at spawn time in slice I/1c.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolPack {
    /// Pack identifier, e.g. `rust-cargo`.
    pub name: String,
    /// Monotonic version; mirrors [`AgentRole::version`] semantics.
    pub version: u32,
    /// Package names to install at spawn via the consuming role's
    /// `package_manager`; appended to `AgentRole.binaries` (deduplicated by
    /// the merge logic in slice I/1c).
    #[serde(default)]
    pub binaries: Vec<String>,
    /// Bash lines prepended to the role's `entrypoint_script`; useful for
    /// `rustup-init`, `cargo install`, or `PATH` setup.
    #[serde(default)]
    pub container_bootstrap: Vec<String>,
    /// Tool allowlist patterns appended to the role's `allowed_tools`
    /// (e.g. `Bash(cargo:*)`, `Read`, `Bash(cfdb:*)`).
    #[serde(default)]
    pub allowed_tools_added: Vec<String>,
    /// Markdown fragment concatenated to `AgentRole.system_prompt` at spawn
    /// time, separated by two newlines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt_fragment: Option<String>,
}

/// `binaries`: append, dedup by string equality preserving first occurrence
/// (role's binaries first, then each pack's binaries in pack-list order).
fn merge_binaries(merged: &mut AgentRole, packs: &[ToolPack]) {
    for p in packs {
        for b in &p.binaries {
            if !merged.binaries.iter().any(|existing| existing == b) {
                merged.binaries.push(b.clone());
            }
        }
    }
}

/// `allowed_tools`: append each pack's `allowed_tools_added`. If
/// `role.allowed_tools` is `None`, packs' contributions become the role's
/// `allowed_tools` (only if any pack contributes; otherwise stays `None`).
fn merge_allowed_tools(merged: &mut AgentRole, packs: &[ToolPack]) {
    let pack_tools: Vec<String> = packs
        .iter()
        .flat_map(|p| p.allowed_tools_added.iter().cloned())
        .collect();
    if !pack_tools.is_empty() {
        match merged.allowed_tools.as_mut() {
            Some(a) => a.0.extend(pack_tools),
            None => merged.allowed_tools = Some(AllowedTools(pack_tools)),
        }
    }
}

/// `system_prompt`: append each pack's fragment, separated by two newlines.
/// `None+None` stays `None`; `None+Some(fragment)` becomes `Some(fragment)`;
/// `Some(prompt)` stays `Some(prompt)` when the pack contributes `None`.
fn merge_system_prompt(merged: &mut AgentRole, packs: &[ToolPack]) {
    for p in packs {
        if let Some(frag) = &p.system_prompt_fragment {
            merged.system_prompt = match merged.system_prompt.take() {
                Some(prev) => Some(format!("{prev}\n\n{frag}")),
                None => Some(frag.clone()),
            };
        }
    }
}

/// `entrypoint_script`: prepend each pack's `container_bootstrap` lines (in
/// pack-list order, in entry order within each pack), then a newline separator
/// before the role's own script body.
fn merge_entrypoint_script(merged: &mut AgentRole, packs: &[ToolPack]) {
    let bootstrap_lines: Vec<String> = packs
        .iter()
        .flat_map(|p| p.container_bootstrap.iter().cloned())
        .collect();
    if !bootstrap_lines.is_empty() {
        let mut ep = bootstrap_lines.join("\n");
        ep.push('\n');
        ep.push_str(&merged.entrypoint_script);
        merged.entrypoint_script = ep;
    }
}

/// Pure merge: produce a new [`AgentRole`] that combines the input role with
/// the contributions of the given packs. The input role is not mutated. Merge
/// semantics:
///
/// - `binaries`: appended after the role's binaries; deduplicated by string
///   equality, preserving first-occurrence order (role's binaries first,
///   then each pack's binaries in pack-list order).
/// - `allowed_tools`: each pack's `allowed_tools_added` is appended to the
///   role's `allowed_tools`. If `role.allowed_tools` is `None`, packs'
///   contributions become the role's `allowed_tools` (only if any pack
///   contributes; otherwise stays `None`).
/// - `system_prompt`: each pack's `system_prompt_fragment` is appended to
///   `role.system_prompt`, separated by two newlines. `None+None` stays
///   `None`; `None+Some(fragment)` becomes `Some(fragment)`; `Some(prompt)`
///   stays `Some(prompt)` when the pack contributes `None`.
/// - `entrypoint_script`: each pack's `container_bootstrap` lines are
///   prepended (in pack-list order, in entry order within each pack) to the
///   role's `entrypoint_script`. Each line is its own bash statement, joined
///   by newlines, then a newline separator before the role's own script body.
///
/// All other [`AgentRole`] fields (image, package_manager, mcp_servers,
/// permit_scope, passthru_env, mounts, etc.) come from the input role
/// unchanged.
#[must_use]
pub fn merge_role_with_packs(role: &AgentRole, packs: &[ToolPack]) -> AgentRole {
    let mut merged = role.clone();
    if packs.is_empty() {
        return merged;
    }
    merge_binaries(&mut merged, packs);
    merge_allowed_tools(&mut merged, packs);
    merge_system_prompt(&mut merged, packs);
    merge_entrypoint_script(&mut merged, packs);
    merged
}
