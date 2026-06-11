use anyhow::{anyhow, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::process::Command;

/// Walk `cargo metadata --format-version 1` to compute the
/// reverse-dependency closure of `changed_crates` over workspace
/// members. The closure contains every workspace package that is in
/// `changed_crates` OR depends transitively on any package in it.
///
/// Returns an empty vector when `changed_crates` is empty. Errors on
/// `cargo metadata` invocation failure or JSON parse failure.
pub fn compute_rev_deps_closure(changed_crates: &[String]) -> Result<Vec<String>> {
    if changed_crates.is_empty() {
        return Ok(Vec::new());
    }
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1"])
        .output()
        .map_err(|e| anyhow!("failed to spawn cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| anyhow!("failed to parse cargo metadata JSON: {e}"))?;
    rev_deps_closure_from_metadata(&metadata, changed_crates)
}

/// Pure helper that operates on a parsed `cargo metadata` document.
/// Exposed for unit testing without spawning cargo.
pub fn rev_deps_closure_from_metadata(
    metadata: &serde_json::Value,
    changed_crates: &[String],
) -> Result<Vec<String>> {
    if changed_crates.is_empty() {
        return Ok(Vec::new());
    }

    let ws_member_ids = extract_workspace_member_ids(metadata)?;
    let packages = extract_packages(metadata)?;
    let ws_names = collect_workspace_package_names(packages, &ws_member_ids);
    let forward_deps = build_forward_workspace_deps(packages, &ws_member_ids, &ws_names);
    let reverse_deps = invert_to_reverse_deps(forward_deps);
    let closure = traverse_rev_deps_closure(&reverse_deps, changed_crates);

    Ok(closure.into_iter().collect())
}

fn extract_workspace_member_ids(metadata: &serde_json::Value) -> Result<HashSet<String>> {
    Ok(metadata
        .get("workspace_members")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("cargo metadata: workspace_members missing or not an array"))?
        .iter()
        .filter_map(|v| v.as_str().map(String::from))
        .collect())
}

fn extract_packages(metadata: &serde_json::Value) -> Result<&Vec<serde_json::Value>> {
    metadata
        .get("packages")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("cargo metadata: packages missing or not an array"))
}

fn collect_workspace_package_names(
    packages: &[serde_json::Value],
    ws_member_ids: &HashSet<String>,
) -> HashSet<String> {
    let mut ws_names: HashSet<String> = HashSet::new();
    for pkg in packages {
        let id = pkg.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if ws_member_ids.contains(id) {
            if let Some(name) = pkg.get("name").and_then(|v| v.as_str()) {
                ws_names.insert(name.to_string());
            }
        }
    }
    ws_names
}

fn build_forward_workspace_deps(
    packages: &[serde_json::Value],
    ws_member_ids: &HashSet<String>,
    ws_names: &HashSet<String>,
) -> HashMap<String, HashSet<String>> {
    let mut forward_deps: HashMap<String, HashSet<String>> = HashMap::new();
    for pkg in packages {
        let Some((name, ws_deps)) = workspace_deps_for_package(pkg, ws_member_ids, ws_names) else {
            continue;
        };
        forward_deps.entry(name).or_default().extend(ws_deps);
    }
    forward_deps
}

fn workspace_deps_for_package(
    pkg: &serde_json::Value,
    ws_member_ids: &HashSet<String>,
    ws_names: &HashSet<String>,
) -> Option<(String, HashSet<String>)> {
    let id = pkg.get("id").and_then(|v| v.as_str()).unwrap_or("");
    if !ws_member_ids.contains(id) {
        return None;
    }
    let name = pkg.get("name").and_then(|v| v.as_str())?.to_string();
    let deps = pkg
        .get("dependencies")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|dep| dep.get("name").and_then(|v| v.as_str()))
                .filter(|n| ws_names.contains(*n))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some((name, deps))
}

fn invert_to_reverse_deps(
    forward_deps: HashMap<String, HashSet<String>>,
) -> HashMap<String, HashSet<String>> {
    let mut reverse_deps: HashMap<String, HashSet<String>> = HashMap::new();
    for (pkg, deps) in forward_deps {
        for d in deps {
            reverse_deps.entry(d).or_default().insert(pkg.clone());
        }
    }
    reverse_deps
}

fn traverse_rev_deps_closure(
    reverse_deps: &HashMap<String, HashSet<String>>,
    seeds: &[String],
) -> BTreeSet<String> {
    let mut closure: BTreeSet<String> = BTreeSet::new();
    let mut queue: Vec<String> = seeds.to_vec();
    while let Some(node) = queue.pop() {
        if closure.contains(&node) {
            continue;
        }
        enqueue_reverse_deps(reverse_deps, &node, &closure, &mut queue);
        closure.insert(node);
    }
    closure
}

fn enqueue_reverse_deps(
    reverse_deps: &HashMap<String, HashSet<String>>,
    node: &str,
    closure: &BTreeSet<String>,
    queue: &mut Vec<String>,
) {
    if let Some(rdeps) = reverse_deps.get(node) {
        for r in rdeps {
            if !closure.contains(r) {
                queue.push(r.clone());
            }
        }
    }
}
