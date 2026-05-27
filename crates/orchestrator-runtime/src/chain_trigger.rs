use orchestrator_types::{Brief, RoutedMessage};
use std::collections::HashSet;

/// Anchor for `orchestration.md ## OutboxChainTrigger` H2.
/// Marker struct only — the chain-trigger behavior lives in the free
/// functions below. `#[allow(dead_code)]` because the marker has no
/// runtime use until Step 6c's marker promotion (deferred to issue #1221).
#[allow(dead_code)]
pub struct OutboxChainTrigger;

/// Combine chain-trigger paths from the brief payload and every accumulated
/// role-outbox message, then de-duplicate while preserving first-seen order.
pub(crate) fn collect_chain_paths(
    brief_payload: &serde_json::Value,
    messages: &[RoutedMessage],
) -> Vec<String> {
    let mut paths = next_brief_paths(brief_payload);
    for msg in messages {
        paths.extend(next_brief_paths(&msg.payload));
    }
    let mut seen: HashSet<String> = HashSet::new();
    paths.retain(|p| seen.insert(p.clone()));
    paths
}

/// Extract the ordered list of next-brief file paths from `payload`.
/// Plural `next_brief_refs` (array of strings) takes precedence; falls back
/// to singular `next_brief_ref` for backward compatibility. Non-string
/// entries in the plural array are logged at WARN and skipped.
fn next_brief_paths(payload: &serde_json::Value) -> Vec<String> {
    if let Some(arr) = payload.get("next_brief_refs").and_then(|v| v.as_array()) {
        let mut paths = Vec::with_capacity(arr.len());
        for v in arr {
            match v.as_str() {
                Some(s) => paths.push(s.to_string()),
                None => {
                    tracing::warn!(value = %v, "chain: next_brief_refs entry is not a string; skipping");
                }
            }
        }
        return paths;
    }
    if let Some(s) = payload.get("next_brief_ref").and_then(|v| v.as_str()) {
        return vec![s.to_string()];
    }
    Vec::new()
}

/// Read and deserialize a Brief from `path`. Returns `None` on read or parse
/// failure; each is logged at WARN so the chain-trigger loop can skip the
/// bad entry without aborting the others.
pub(crate) async fn load_next_brief(path: &str) -> Option<Brief> {
    match tokio::fs::read_to_string(path).await {
        Ok(text) => match serde_json::from_str::<Brief>(&text) {
            Ok(b) => Some(b),
            Err(e) => {
                tracing::warn!(path=%path, error=%e, "chain: next brief JSON parse failed");
                None
            }
        },
        Err(e) => {
            tracing::warn!(path=%path, error=%e, "chain: next brief file read failed");
            None
        }
    }
}
