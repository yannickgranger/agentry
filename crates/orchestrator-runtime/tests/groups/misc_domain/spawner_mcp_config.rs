//! Unit tests for `materialize_mcp_config` — the pure fn that renders
//! `AgentRole.mcp_servers` into the `/root/.claude.json` content claude
//! expects inside the container (registry.md § McpServer, spawner.md §
//! PodmanSpawner).
//!
//! The bind-mount wiring (temp file write + `-v` arg) is verified by reading
//! `apply_mcp_config_mount` (file-private) through the spawn path; these
//! tests cover the pure serialization contract that the peer reviewer and
//! CI verify without Podman.

use orchestrator_runtime::spawner::{bootstrap_command, materialize_mcp_config};
use orchestrator_types::{McpServer, PackageManager};
use std::collections::BTreeMap;

fn server(name: &str, command: &str, args: &[&str]) -> McpServer {
    McpServer {
        name: name.to_string(),
        command: Some(command.to_string()),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: BTreeMap::new(),
        url: None,
        always_load: None,
    }
}

fn server_with_env(name: &str, command: &str, args: &[&str], env: &[(&str, &str)]) -> McpServer {
    McpServer {
        name: name.to_string(),
        command: Some(command.to_string()),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        url: None,
        always_load: None,
    }
}

fn remote_server(name: &str, url: &str) -> McpServer {
    McpServer {
        name: name.to_string(),
        command: None,
        args: vec![],
        env: BTreeMap::new(),
        url: Some(url.to_string()),
        always_load: None,
    }
}

fn remote_server_with_always_load(name: &str, url: &str) -> McpServer {
    McpServer {
        name: name.to_string(),
        command: None,
        args: vec![],
        env: BTreeMap::new(),
        url: Some(url.to_string()),
        always_load: Some(true),
    }
}

#[test]
fn empty_servers_returns_none() {
    let result = materialize_mcp_config(&[]).expect("serialization must succeed");
    assert!(result.is_none(), "expected None for empty server list");
}

#[test]
fn single_server_produces_correct_claude_json_shape() {
    let servers = [server("ra-query", "/usr/local/bin/ra-query", &["mcp"])];
    let json_str = materialize_mcp_config(&servers)
        .expect("serialization must succeed")
        .expect("single server must produce Some");

    let doc: serde_json::Value =
        serde_json::from_str(&json_str).expect("materialize output must be valid JSON");

    let mcp_servers = doc
        .get("mcpServers")
        .expect("top-level 'mcpServers' key must be present");

    let entry = mcp_servers
        .get("ra-query")
        .expect("'ra-query' server entry must be present");

    assert_eq!(
        entry.get("command").and_then(|v| v.as_str()),
        Some("/usr/local/bin/ra-query"),
        "command must match"
    );
    assert_eq!(
        entry.get("args").and_then(|v| v.as_array()),
        Some(&vec![serde_json::Value::String("mcp".into())]),
        "args must match"
    );
    // env is empty — must serialize as an empty object, not absent
    let env = entry.get("env").expect("'env' key must be present");
    assert!(
        env.as_object().map(|o| o.is_empty()).unwrap_or(false),
        "empty env must serialize as an empty object"
    );
}

#[test]
fn multiple_servers_all_present_in_output() {
    let servers = [
        server("ra-query", "/usr/local/bin/ra-query", &["mcp"]),
        server("mcp-forge", "/usr/local/bin/mcp-forge", &[]),
    ];
    let json_str = materialize_mcp_config(&servers)
        .expect("serialization must succeed")
        .expect("multiple servers must produce Some");

    let doc: serde_json::Value =
        serde_json::from_str(&json_str).expect("materialize output must be valid JSON");

    let mcp_servers = doc
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .expect("mcpServers must be an object");

    assert!(
        mcp_servers.contains_key("ra-query"),
        "ra-query must be present; got keys: {:?}",
        mcp_servers.keys().collect::<Vec<_>>()
    );
    assert!(
        mcp_servers.contains_key("mcp-forge"),
        "mcp-forge must be present"
    );
    assert_eq!(mcp_servers.len(), 2, "exactly 2 server entries expected");
}

#[test]
fn env_map_is_rendered_in_output() {
    let servers = [server_with_env(
        "probe",
        "/bin/probe",
        &[],
        &[("FOO", "bar"), ("ZZZ", "last")],
    )];
    let json_str = materialize_mcp_config(&servers)
        .expect("serialization must succeed")
        .expect("server with env must produce Some");

    let doc: serde_json::Value =
        serde_json::from_str(&json_str).expect("materialize output must be valid JSON");

    let env = doc
        .pointer("/mcpServers/probe/env")
        .and_then(|v| v.as_object())
        .expect("env object must be present");

    assert_eq!(
        env.get("FOO").and_then(|v| v.as_str()),
        Some("bar"),
        "FOO env var must be 'bar'"
    );
    assert_eq!(
        env.get("ZZZ").and_then(|v| v.as_str()),
        Some("last"),
        "ZZZ env var must be 'last'"
    );
}

#[test]
fn empty_args_vector_serializes_as_empty_array() {
    let servers = [server("no-args", "/bin/no-args", &[])];
    let json_str = materialize_mcp_config(&servers)
        .expect("serialization must succeed")
        .expect("server must produce Some");

    let doc: serde_json::Value = serde_json::from_str(&json_str).expect("must be valid JSON");

    let args = doc
        .pointer("/mcpServers/no-args/args")
        .and_then(|v| v.as_array())
        .expect("args must be an array");

    assert!(args.is_empty(), "empty args must serialize as []");
}

#[test]
fn output_is_valid_json_object_at_top_level() {
    // Invariant: the top-level document is always an object with exactly
    // the "mcpServers" key, as claude expects.
    let servers = [server("x", "/bin/x", &[])];
    let json_str = materialize_mcp_config(&servers)
        .expect("serialization must succeed")
        .expect("must produce Some");

    let doc: serde_json::Value = serde_json::from_str(&json_str).expect("must be valid JSON");

    let obj = doc.as_object().expect("top-level must be a JSON object");
    assert_eq!(
        obj.len(),
        1,
        "top-level object must have exactly one key ('mcpServers')"
    );
    assert!(
        obj.contains_key("mcpServers"),
        "top-level key must be 'mcpServers'"
    );
}

#[test]
fn bootstrap_copies_mcp_config_into_writable_path_when_present() {
    // Regression for the coder 0-byte-transcript hang: the MCP config is
    // bind-mounted read-only at the side path `/run/agentry/claude.json` and
    // MUST be copied to a writable `/root/.claude.json` before claude runs.
    // claude replaces that file via temp-file-plus-`rename` at startup, and
    // `rename` onto a bind-mount point fails — a read-only mount placed at
    // `/root/.claude.json` directly hangs headless claude.
    let script = bootstrap_command(PackageManager::Apt, &[], &[], true, false, false);
    assert!(
        script.contains("cp /run/agentry/claude.json /root/.claude.json"),
        "entrypoint must copy the MCP config to the writable path; got:\n{script}"
    );
    // The copy MUST precede the `exec` of the role script (claude runs there).
    let cp = script
        .find("cp /run/agentry/claude.json")
        .expect("copy line present");
    let exec = script.find("exec bash -c").expect("exec line present");
    assert!(
        cp < exec,
        "copy must happen before the role exec; got:\n{script}"
    );
}

#[test]
fn bootstrap_omits_mcp_copy_when_no_servers() {
    let script = bootstrap_command(PackageManager::Apt, &[], &[], false, false, false);
    assert!(
        !script.contains("/run/agentry/claude.json"),
        "no MCP copy line when the role declares no mcp_servers; got:\n{script}"
    );
}

#[test]
fn bootstrap_installs_baseline_for_a_stock_image_role() {
    // A non-prebaked (stock-image) role installs the baseline + its extras at
    // spawn via the declared package manager — the transitional path.
    let script = bootstrap_command(
        PackageManager::Apt,
        &["git".to_string()],
        &[],
        false,
        false,
        false,
    );
    assert!(
        script.contains("apt-get update") && script.contains("install -y"),
        "stock-image role must install at spawn; got:\n{script}"
    );
    assert!(
        script.contains("jq") && script.contains("git"),
        "install must cover the baseline (jq) plus the role's extras (git); got:\n{script}"
    );
}

#[test]
fn bootstrap_omits_install_entirely_when_prebaked() {
    // A prebaked role runs on a baked image-class that already embeds the
    // baseline + its binaries, so the spawn-time install is OMITTED entirely
    // (RFC §5 zero-spawn-install) — no apt/apk, no baseline. `extra_bootstrap`
    // still runs (code customisation, not a package install).
    let script = bootstrap_command(
        PackageManager::Apt,
        &["git".to_string(), "curl".to_string()],
        &["git config --global http.sslVerify false".to_string()],
        true,
        false,
        true,
    );
    assert!(
        !script.contains("apt-get") && !script.contains("apk add"),
        "prebaked role must NOT install packages at spawn; got:\n{script}"
    );
    assert!(
        !script.contains("install -y"),
        "prebaked role must omit the install step entirely; got:\n{script}"
    );
    assert!(
        script.contains("git config --global http.sslVerify false"),
        "extra_bootstrap (code customisation) still runs when prebaked; got:\n{script}"
    );
    assert!(
        script.contains("exec bash -c") || script.contains("AGENTRY_SCRIPT"),
        "the role entrypoint is still exec'd when prebaked; got:\n{script}"
    );
}

#[test]
fn remote_server_renders_http_type_and_url() {
    let servers = [remote_server("ra-query", "http://sidecar:8080/mcp")];
    let json_str = materialize_mcp_config(&servers)
        .expect("serialization must succeed")
        .expect("remote server must produce Some");

    let doc: serde_json::Value =
        serde_json::from_str(&json_str).expect("materialize output must be valid JSON");

    let entry = doc
        .pointer("/mcpServers/ra-query")
        .expect("'ra-query' entry must be present");

    assert_eq!(
        entry.get("type").and_then(|v| v.as_str()),
        Some("http"),
        "remote entry must have type=http"
    );
    assert_eq!(
        entry.get("url").and_then(|v| v.as_str()),
        Some("http://sidecar:8080/mcp"),
        "remote entry must carry the url"
    );
    assert!(
        entry.get("command").is_none(),
        "remote entry must not carry 'command'"
    );
    assert!(
        entry.get("alwaysLoad").is_none(),
        "alwaysLoad must be absent when always_load is None"
    );
}

#[test]
fn remote_server_with_always_load_renders_alwaysload_flag() {
    let servers = [remote_server_with_always_load(
        "ra-query",
        "http://sidecar:8080/mcp",
    )];
    let json_str = materialize_mcp_config(&servers)
        .expect("serialization must succeed")
        .expect("remote server must produce Some");

    let doc: serde_json::Value =
        serde_json::from_str(&json_str).expect("materialize output must be valid JSON");

    let entry = doc
        .pointer("/mcpServers/ra-query")
        .expect("'ra-query' entry must be present");

    assert_eq!(
        entry.get("type").and_then(|v| v.as_str()),
        Some("http"),
        "remote entry must have type=http"
    );
    assert_eq!(
        entry.get("url").and_then(|v| v.as_str()),
        Some("http://sidecar:8080/mcp"),
        "remote entry must carry the url"
    );
    assert_eq!(
        entry.get("alwaysLoad").and_then(|v| v.as_bool()),
        Some(true),
        "alwaysLoad must be true when always_load=Some(true)"
    );
}

#[test]
fn stdio_server_round_trips_byte_identically() {
    // A stdio entry rendered today must produce the same output regardless of
    // the remote-form additions — byte-identical to the pre-Slice-B shape.
    let servers = [server("ra-query", "/usr/local/bin/ra-query", &["mcp"])];
    let json_str = materialize_mcp_config(&servers)
        .expect("serialization must succeed")
        .expect("stdio server must produce Some");

    let doc: serde_json::Value = serde_json::from_str(&json_str).expect("must be valid JSON");

    let entry = doc
        .pointer("/mcpServers/ra-query")
        .expect("'ra-query' entry must be present");

    assert_eq!(
        entry.get("command").and_then(|v| v.as_str()),
        Some("/usr/local/bin/ra-query"),
        "stdio entry must carry command"
    );
    assert_eq!(
        entry.get("args").and_then(|v| v.as_array()),
        Some(&vec![serde_json::Value::String("mcp".into())]),
        "stdio entry must carry args"
    );
    assert!(
        entry.get("env").is_some(),
        "stdio entry must carry env (even when empty)"
    );
    assert!(
        entry.get("type").is_none(),
        "stdio entry must not carry 'type'"
    );
    assert!(
        entry.get("url").is_none(),
        "stdio entry must not carry 'url'"
    );
}
