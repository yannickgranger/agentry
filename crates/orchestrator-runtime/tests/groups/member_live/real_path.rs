//! Live verification (gated): the REAL coder seed → `render` → `spawn_member`
//! end-to-end against real podman + the baked `agentry-ra-query` image. This exercises
//! the actual production primitives (not a hand-typed argv): the seed deserialises, the
//! render seam carries the declared member into the Batch, `container_run_args` realises
//! it, and `spawn_member`'s readiness loop confirms the `/mcp` probe passes.
//!
//!   cargo test -p orchestrator-runtime --test member_live -- --ignored --nocapture

use orchestrator_runtime::spawner::{
    member_container_name, member_mcp_url, point_remote_mcp_at, spawn_member,
};
use orchestrator_types::{AgentRole, Brief, VersionedRef};
use provisioning::render;
use provisioning_model::{ContainerProbe, VolumeSource, Workload};
use provisioning_podman::container_run_args;

#[tokio::test]
#[ignore = "live: needs podman + the baked agentry-ra-query image + agentry-net"]
async fn real_coder_seed_renders_and_spawns_a_working_ra_query_member() {
    // 1. The REAL coder seed deserialises into an AgentRole carrying the declared member.
    let seed = include_str!("../../../../../seed/roles/coder-claude-agentry-v1.json");
    let role: AgentRole = serde_json::from_str(seed).expect("coder seed deserialises as AgentRole");
    assert_eq!(
        role.members.len(),
        1,
        "coder declares exactly one non-primary member"
    );

    // 2. A tiny real Rust workspace for ra-query to index.
    let ws = std::env::temp_dir().join(format!("raq-verify-{}", std::process::id()));
    std::fs::create_dir_all(ws.join("src")).expect("create workspace dir");
    std::fs::write(
        ws.join("Cargo.toml"),
        "[package]\nname = \"v\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    std::fs::write(ws.join("src/lib.rs"), "pub fn f() -> u32 { 7 }\n").expect("write lib.rs");

    let brief = Brief::new(
        "verify",
        VersionedRef::new("agentry-self-host-v0", 1),
        serde_json::json!({}),
    );

    // 3. The REAL render seam produces the Batch from the seed role.
    let workspace = Some(VolumeSource::HostBind {
        host_path: ws.display().to_string(),
    });
    let Workload::Batch(batch) = render(&role, &brief, workspace) else {
        panic!("render produced a Batch");
    };
    let non_primary: Vec<_> = batch
        .members()
        .iter()
        .filter(|m| m.name() != batch.primary())
        .collect();
    assert_eq!(
        non_primary.len(),
        1,
        "render carried the declared non-primary member into the Batch"
    );
    let member = non_primary[0];

    // 4. Resolve the workspace mount from the declared volume (mirrors resolve_member_mounts).
    let vm = &member.volume_mounts()[0];
    let vol = batch
        .volumes()
        .iter()
        .find(|v| v.name == vm.volume)
        .expect("workspace volume declared in the unit");
    let VolumeSource::HostBind { host_path } = &vol.source else {
        panic!("workspace volume is a HostBind in this realisation");
    };
    let mount = format!(
        "{host_path}:{}{}",
        vm.path,
        if vm.readonly { ":ro" } else { "" }
    );

    // 5. Realise the argv + spawn via the REAL fns; readiness = the declared Http /mcp probe.
    let name = member_container_name(&brief.id, 0);
    let label = orchestrator_runtime::spawner::brief_label(&brief.id.0);
    let args = container_run_args(member, &name, &label, std::slice::from_ref(&mount));
    let port = member.ports().first().copied().expect("declared port");
    let probe = member.container_probes().first();
    let guard = spawn_member(&name, &args, port, probe)
        .await
        .expect("declared ra-query member spawns and its /mcp readiness probe passes");
    assert_eq!(guard.name(), name);

    // 6. The coder's url-form MCP entry is pointed at the deterministic address the
    //    member actually runs at — the name it was spawned with.
    let path = match probe {
        Some(ContainerProbe::Http { path, .. }) => path.as_str(),
        _ => "",
    };
    let url = member_mcp_url(&name, port, path);
    let pointed = point_remote_mcp_at(role, &url);
    assert_eq!(pointed.mcp_servers[0].url.as_deref(), Some(url.as_str()));
    assert!(
        url.contains(&name),
        "coder reaches the member at the name it was spawned with: url={url} name={name}"
    );

    // teardown: guard Drop removes the container.
    drop(guard);
    let _ = std::fs::remove_dir_all(&ws);
}
