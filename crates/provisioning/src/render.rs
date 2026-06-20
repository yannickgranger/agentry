//! The render seam (RFC-declarative-workloads §6) — the pure substitution of a
//! resolved [`AgentRole`] plus its [`Brief`] into a per-brief [`Workload::Batch`].
//!
//! `render` **substitutes declared data; it never infers structure.** The role's
//! own container becomes the **primary** member (the one the daemon feeds the brief
//! bundle to and reads agent events from), and the role's declared non-primary
//! [`members`](AgentRole::members) become the co-scheduled members — a **uniform**
//! list, every entry the same kind of `ContainerSpec`, the only distinction being
//! which one is the primary (RFC-uniform-workload-members §2). The role's
//! `workspace_mount` plus the workspace [`VolumeSource`] become a named `workspace`
//! [`Volume`]. It is a **pure function**: no Redis, no I/O. The daemon composition
//! root pre-fetches the role and resolves the workspace source (the async git-clone
//! resolution `resolve_repo_for_brief` performs); `render` only assembles, so the
//! engine never fetches its own inputs (RFC §6, §16).
//!
//! **The declared/realised boundary.** The runtime env the podman spawn path
//! builds — loopback-rewritten redis / meili URLs, brief-context vars, sccache /
//! TLS / recon flags — needs I/O (reading orchestratord's own env) and is
//! podman-specific, so it is the backend's **realisation** of the declared
//! `Workload`, not `render`'s concern. `render` declares only the role's STATIC
//! declared env: its `passthru_env` names as [`EnvValue::From`] references the
//! backend resolves. Likewise the entrypoint-script delivery and the run command
//! are backend realisation — the declared primary carries no command.
//!
//! See `specs/concepts/provisioning.md ## ContainerSpec` (the render seam).

use orchestrator_types::{AgentRole, Brief};
use provisioning_model::workload::{
    Completion, DeclaredContainerSpec, EnvEntry, EnvValue, OnFailure, VolumeMount,
};
use provisioning_model::{BatchSpec, ContainerSpec, Volume, VolumeSource, Workload};

/// The unit-scoped name of the workspace volume — the single name the primary
/// container's mount, the declared non-primary members' mounts (carried in role
/// data), and the `Volume` itself all reference. Mount-by-name is the linkage; the
/// source is the `Volume`'s concern, not the mounting container's (RFC §4).
const WORKSPACE_VOLUME: &str = "workspace";

/// Render a resolved [`AgentRole`] and its [`Brief`] into the per-brief
/// [`Workload::Batch`] (RFC-declarative-workloads §6, RFC-uniform-workload-members §2).
///
/// Substitutes the role's declared data into the `Batch`: the role's `image`,
/// `workspace_mount` (as a mount of the named `workspace` volume), and `passthru_env`
/// (as `From` references) become the **primary** member, identified by the role name;
/// the role's declared non-primary `members` become the rest of the uniform member
/// list; and the `workspace` source — resolved upstream and passed in as `workspace`,
/// or `None` for a role with no checkout — becomes the named `workspace` `Volume`. The
/// unit name is the brief id paired with the role name; `primary` is the role name.
/// Completion is the primary's (`AllSucceed` / `Fail`); the non-primary members are
/// co-scheduled infrastructure the `BatchSpec` excludes from completion.
///
/// Pure: it performs no I/O and infers nothing. The runtime env, the entrypoint
/// delivery, and the git-clone resolution are the backend's realisation.
#[must_use]
pub fn render(role: &AgentRole, brief: &Brief, workspace: Option<VolumeSource>) -> Workload {
    let env = role
        .passthru_env
        .iter()
        .map(|name| EnvEntry {
            key: name.clone(),
            value: EnvValue::From(name.clone()),
        })
        .collect();

    let volume_mounts = role
        .workspace_mount
        .iter()
        .map(|m| VolumeMount {
            volume: WORKSPACE_VOLUME.to_string(),
            path: m.container_path.clone(),
            readonly: m.readonly,
        })
        .collect();

    // The primary member — the agent's own container, identified by the role name. The
    // daemon feeds it the brief bundle and reads its events; that interaction (not its
    // shape) is the only thing distinguishing it from the other members.
    let primary = role.name.to_string();
    let primary_member = ContainerSpec::from_declared(DeclaredContainerSpec {
        name: primary.clone(),
        image: role.image.clone(),
        command: Vec::new(),
        env,
        volume_mounts,
        ports: Vec::new(),
        container_probes: Vec::new(),
        resources: None,
    });

    // The uniform member list: the primary first, then the role's declared non-primary
    // members substituted as-is — each is just another container of the unit.
    let members = std::iter::once(primary_member)
        .chain(
            role.members
                .iter()
                .cloned()
                .map(ContainerSpec::from_declared),
        )
        .collect();

    let volumes = workspace
        .map(|source| {
            vec![Volume {
                name: WORKSPACE_VOLUME.to_string(),
                source,
            }]
        })
        .unwrap_or_default();

    Workload::Batch(
        BatchSpec::new(
            format!("{}-{}", brief.id.0, role.name),
            members,
            primary,
            volumes,
            Completion::AllSucceed,
            OnFailure::Fail,
        )
        .expect(
            "primary is the member render just prepended to the list, which implies new() succeeds",
        ),
    )
}
