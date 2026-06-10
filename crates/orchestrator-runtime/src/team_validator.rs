//! Pure-logic validator for [`TeamTopology`].
//!
//! Runs six independent checks against a topology and a list of registered
//! roles, returning the union of every violation found (no short-circuit).
//! Has no I/O, no Redis access, no async — callers pass borrowed inputs and
//! receive an owned vector back.
//!
//! Vocabulary integrity (rejecting unknown fields at parse time) is provided
//! structurally by `#[serde(deny_unknown_fields)]` on the workflow types; it
//! is not a runtime check here.

use orchestrator_types::{MessageEdge, RoleName, RoleRef, TeamTopology};
use std::collections::{HashMap, HashSet};

/// One violation surfaced by [`validate`]. The `path` names the offending
/// field (e.g. `"roles[2]"`, `"message_graph[0].from"`, `"terminal_role"`),
/// `kind` classifies it, and `detail` is a human-readable description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamValidationViolation {
    pub path: String,
    pub kind: ViolationKind,
    pub detail: String,
}

/// Categories of failures the validator surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViolationKind {
    /// Type-integrity failure (empty/zero where a non-empty/non-zero value is required).
    Type,
    /// Reference-integrity failure (a name does not resolve in its target set).
    Reference,
    /// Topological failure (no entry, unreachable terminal, orphaned role).
    Topological,
    /// `message_graph` contains a cycle.
    Acyclic,
    /// Multiple roles have no outbound edges, or the unique sink is not `terminal_role`.
    MultipleTerminals,
    /// The resolved rework addressee for a role with inbound edges is not the DAG entry node.
    ReworkAddresseeNotEntry,
}

/// Run every check and return the union of violations. Does not short-circuit.
#[must_use]
pub fn validate(
    topology: &TeamTopology,
    registered_roles: &[(RoleName, u32)],
) -> Vec<TeamValidationViolation> {
    let mut out = Vec::new();
    check_type_integrity(topology, &mut out);
    check_reference_integrity(topology, registered_roles, &mut out);
    check_topological_integrity(topology, &mut out);
    check_acyclic(topology, &mut out);
    check_single_terminal(topology, &mut out);
    check_rework_addressee_is_entry(topology, &mut out);
    out
}

fn check_type_integrity(topology: &TeamTopology, out: &mut Vec<TeamValidationViolation>) {
    if topology.version == 0 {
        out.push(TeamValidationViolation {
            path: "version".into(),
            kind: ViolationKind::Type,
            detail: "version must be > 0".into(),
        });
    }
    if topology.name.0.is_empty() {
        out.push(TeamValidationViolation {
            path: "name".into(),
            kind: ViolationKind::Type,
            detail: "name must be non-empty".into(),
        });
    }
    if topology.roles.is_empty() {
        out.push(TeamValidationViolation {
            path: "roles".into(),
            kind: ViolationKind::Type,
            detail: "roles[] must be non-empty".into(),
        });
    }
    if topology.terminal_role.name.0.is_empty() {
        out.push(TeamValidationViolation {
            path: "terminal_role".into(),
            kind: ViolationKind::Type,
            detail: "terminal_role must be non-empty".into(),
        });
    }
}

/// Validates that every non-operator-gated role in `topology.roles` has a
/// matching entry in `registered_set`. Operator-gated nodes are pure topology
/// vertices: they do not spawn containers and therefore do not need a
/// registered AgentRole. The exemption is keyed on the literal string
/// "operator_gated" — the wire-form value.
fn check_role_refs(
    topology: &TeamTopology,
    registered_set: &HashSet<(&RoleName, u32)>,
    out: &mut Vec<TeamValidationViolation>,
) {
    for (i, role) in topology.roles.iter().enumerate() {
        let is_operator_gated = topology
            .node_classes
            .get(&role.name)
            .is_some_and(|c| c.0 == "operator_gated");
        if !is_operator_gated && !registered_set.contains(&(&role.name, role.version)) {
            out.push(TeamValidationViolation {
                path: format!("roles[{i}]"),
                kind: ViolationKind::Reference,
                detail: format!(
                    "role '{}' v{} is not in registered_roles",
                    role.name.0, role.version
                ),
            });
        }
    }
}

/// Validates that every `from`, `to`, and `rework_target` in
/// `topology.message_graph` names a role present in `role_set`.
fn check_edge_refs(
    topology: &TeamTopology,
    role_set: &HashSet<&RoleRef>,
    out: &mut Vec<TeamValidationViolation>,
) {
    for (i, edge) in topology.message_graph.iter().enumerate() {
        if !role_set.contains(&edge.from) {
            out.push(TeamValidationViolation {
                path: format!("message_graph[{i}].from"),
                kind: ViolationKind::Reference,
                detail: format!(
                    "from '{}' v{} is not in topology.roles",
                    edge.from.name.0, edge.from.version
                ),
            });
        }
        if !role_set.contains(&edge.to) {
            out.push(TeamValidationViolation {
                path: format!("message_graph[{i}].to"),
                kind: ViolationKind::Reference,
                detail: format!(
                    "to '{}' v{} is not in topology.roles",
                    edge.to.name.0, edge.to.version
                ),
            });
        }
        if let Some(target) = &edge.rework_target {
            if !role_set.contains(target) {
                out.push(TeamValidationViolation {
                    path: format!("message_graph[{i}].rework_target"),
                    kind: ViolationKind::Reference,
                    detail: format!(
                        "rework_target '{}' v{} is not in topology.roles",
                        target.name.0, target.version
                    ),
                });
            }
        }
    }
}

/// Validates that `topology.terminal_role` names a role present in `role_set`.
fn check_terminal_ref(
    topology: &TeamTopology,
    role_set: &HashSet<&RoleRef>,
    out: &mut Vec<TeamValidationViolation>,
) {
    if !role_set.contains(&topology.terminal_role) {
        out.push(TeamValidationViolation {
            path: "terminal_role".into(),
            kind: ViolationKind::Reference,
            detail: format!(
                "terminal_role '{}' v{} is not in topology.roles",
                topology.terminal_role.name.0, topology.terminal_role.version
            ),
        });
    }
}

fn check_reference_integrity(
    topology: &TeamTopology,
    registered: &[(RoleName, u32)],
    out: &mut Vec<TeamValidationViolation>,
) {
    let registered_set: HashSet<(&RoleName, u32)> =
        registered.iter().map(|(n, v)| (n, *v)).collect();
    let role_set: HashSet<&RoleRef> = topology.roles.iter().collect();
    check_role_refs(topology, &registered_set, out);
    check_edge_refs(topology, &role_set, out);
    check_terminal_ref(topology, &role_set, out);
}

fn build_outbound_adjacency(topology: &TeamTopology) -> HashMap<&RoleRef, Vec<&RoleRef>> {
    let role_set: HashSet<&RoleRef> = topology.roles.iter().collect();
    let mut adj: HashMap<&RoleRef, Vec<&RoleRef>> = HashMap::new();
    for edge in &topology.message_graph {
        if role_set.contains(&edge.from) && role_set.contains(&edge.to) {
            adj.entry(&edge.from).or_default().push(&edge.to);
        }
    }
    adj
}

fn entry_roles(topology: &TeamTopology) -> Vec<&RoleRef> {
    let role_set: HashSet<&RoleRef> = topology.roles.iter().collect();
    let mut has_inbound: HashSet<&RoleRef> = HashSet::new();
    for edge in &topology.message_graph {
        if role_set.contains(&edge.to) {
            has_inbound.insert(&edge.to);
        }
    }
    topology
        .roles
        .iter()
        .filter(|r| !has_inbound.contains(r))
        .collect()
}

fn reachable_from<'a>(
    seeds: &[&'a RoleRef],
    adj: &HashMap<&'a RoleRef, Vec<&'a RoleRef>>,
) -> HashSet<&'a RoleRef> {
    let mut reachable: HashSet<&'a RoleRef> = HashSet::new();
    let mut stack: Vec<&'a RoleRef> = seeds.to_vec();
    while let Some(node) = stack.pop() {
        if reachable.insert(node) {
            if let Some(neighbors) = adj.get(node) {
                for n in neighbors {
                    stack.push(n);
                }
            }
        }
    }
    reachable
}

fn check_topological_integrity(topology: &TeamTopology, out: &mut Vec<TeamValidationViolation>) {
    if topology.roles.is_empty() {
        return;
    }
    let entries = entry_roles(topology);
    if entries.is_empty() {
        out.push(TeamValidationViolation {
            path: "message_graph".into(),
            kind: ViolationKind::Topological,
            detail: "no entry role: every role has an inbound edge".into(),
        });
        return;
    }
    let adj = build_outbound_adjacency(topology);
    let reachable = reachable_from(&entries, &adj);

    let role_set: HashSet<&RoleRef> = topology.roles.iter().collect();
    if role_set.contains(&topology.terminal_role) && !reachable.contains(&topology.terminal_role) {
        out.push(TeamValidationViolation {
            path: "terminal_role".into(),
            kind: ViolationKind::Topological,
            detail: format!(
                "terminal_role '{}' v{} is not reachable from any entry",
                topology.terminal_role.name.0, topology.terminal_role.version
            ),
        });
    }
    flag_orphans(topology, out);
}

fn flag_orphans(topology: &TeamTopology, out: &mut Vec<TeamValidationViolation>) {
    // A role is orphaned when it never appears as `from` or `to` of any edge
    // AND the topology has more than one role (single-role topologies like
    // echo-team are intentionally edgeless).
    if topology.roles.len() <= 1 {
        return;
    }
    let role_set: HashSet<&RoleRef> = topology.roles.iter().collect();
    let mut referenced: HashSet<&RoleRef> = HashSet::new();
    for edge in &topology.message_graph {
        if role_set.contains(&edge.from) {
            referenced.insert(&edge.from);
        }
        if role_set.contains(&edge.to) {
            referenced.insert(&edge.to);
        }
    }
    for (i, role) in topology.roles.iter().enumerate() {
        if !referenced.contains(role) {
            out.push(TeamValidationViolation {
                path: format!("roles[{i}]"),
                kind: ViolationKind::Topological,
                detail: format!(
                    "role '{}' v{} is orphaned: never referenced by any edge",
                    role.name.0, role.version
                ),
            });
        }
    }
}

fn dfs_has_cycle<'a>(
    node: &'a RoleRef,
    adj: &HashMap<&'a RoleRef, Vec<&'a RoleRef>>,
    visited: &mut HashSet<&'a RoleRef>,
    on_stack: &mut HashSet<&'a RoleRef>,
) -> bool {
    if on_stack.contains(node) {
        return true;
    }
    if !visited.insert(node) {
        return false;
    }
    on_stack.insert(node);
    if let Some(neighbors) = adj.get(node) {
        for n in neighbors {
            if dfs_has_cycle(n, adj, visited, on_stack) {
                return true;
            }
        }
    }
    on_stack.remove(node);
    false
}

fn check_acyclic(topology: &TeamTopology, out: &mut Vec<TeamValidationViolation>) {
    let adj = build_outbound_adjacency(topology);
    let mut visited: HashSet<&RoleRef> = HashSet::new();
    let mut on_stack: HashSet<&RoleRef> = HashSet::new();
    for role in &topology.roles {
        if dfs_has_cycle(role, &adj, &mut visited, &mut on_stack) {
            out.push(TeamValidationViolation {
                path: "message_graph".into(),
                kind: ViolationKind::Acyclic,
                detail: "message_graph contains a cycle".into(),
            });
            return;
        }
    }
}

/// Simulate the resolution logic of `resolve_rework_target` in `rework_dispatch.rs`.
/// Priority: first incoming edge with a declared `rework_target` wins; else fall back to
/// the `from` of the first incoming edge. Returns `None` only when `incoming` is empty.
fn first_rework_target(incoming: &[&MessageEdge]) -> Option<RoleRef> {
    for edge in incoming {
        if let Some(target) = &edge.rework_target {
            return Some(target.clone());
        }
    }
    incoming.first().map(|e| e.from.clone())
}

fn rework_addressee_violation(
    idx: usize,
    role: &RoleRef,
    resolved: &RoleRef,
    entries: &[&RoleRef],
) -> TeamValidationViolation {
    let entry_str = entries
        .iter()
        .map(|e| format!("'{}' v{}", e.name.0, e.version))
        .collect::<Vec<_>>()
        .join(", ");
    TeamValidationViolation {
        path: format!("roles[{idx}]"),
        kind: ViolationKind::ReworkAddresseeNotEntry,
        detail: format!(
            "role '{}' v{}: resolved rework addressee '{}' v{} is not the entry node (entry: {})",
            role.name.0, role.version, resolved.name.0, resolved.version, entry_str,
        ),
    }
}

/// For every role with at least one inbound edge, the rework addressee that
/// `resolve_rework_target` would resolve (per `registry.md ## MessageEdge
/// #### Rework routing (rework_target)`) MUST be the DAG entry node.
/// Roles with no inbound edges are out of scope (they are entry nodes themselves).
fn check_rework_addressee_is_entry(
    topology: &TeamTopology,
    out: &mut Vec<TeamValidationViolation>,
) {
    let entries = entry_roles(topology);
    if entries.is_empty() {
        return;
    }
    let entry_set: HashSet<&RoleRef> = entries.iter().copied().collect();
    let role_set: HashSet<&RoleRef> = topology.roles.iter().collect();
    for (i, role) in topology.roles.iter().enumerate() {
        let incoming: Vec<&MessageEdge> = topology
            .message_graph
            .iter()
            .filter(|e| e.to == *role && role_set.contains(&e.from))
            .collect();
        let Some(target) = first_rework_target(&incoming) else {
            continue;
        };
        if !entry_set.contains(&target) {
            out.push(rework_addressee_violation(i, role, &target, &entries));
        }
    }
}

fn check_single_terminal(topology: &TeamTopology, out: &mut Vec<TeamValidationViolation>) {
    if topology.roles.is_empty() {
        return;
    }
    let role_set: HashSet<&RoleRef> = topology.roles.iter().collect();
    let mut has_outbound: HashSet<&RoleRef> = HashSet::new();
    for edge in &topology.message_graph {
        if role_set.contains(&edge.from) {
            has_outbound.insert(&edge.from);
        }
    }
    // Operator-gated nodes may be sinks (no outgoing edges) without being
    // the topology's terminal_role. Exempt them from the multiple-terminals
    // accounting. The exemption is keyed on the literal string
    // "operator_gated" — the wire-form value.
    let sinks: Vec<&RoleRef> = topology
        .roles
        .iter()
        .filter(|r| !has_outbound.contains(r))
        .filter(|r| {
            topology
                .node_classes
                .get(&r.name)
                .is_none_or(|c| c.0 != "operator_gated")
        })
        .collect();
    if sinks.len() > 1 {
        let names: Vec<String> = sinks
            .iter()
            .map(|r| format!("{} v{}", r.name.0, r.version))
            .collect();
        out.push(TeamValidationViolation {
            path: "message_graph".into(),
            kind: ViolationKind::MultipleTerminals,
            detail: format!("multiple roles have no outbound edges: {names:?}"),
        });
    } else if sinks.len() == 1 && sinks[0] != &topology.terminal_role {
        out.push(TeamValidationViolation {
            path: "terminal_role".into(),
            kind: ViolationKind::MultipleTerminals,
            detail: format!(
                "the unique sink role '{}' v{} is not the declared terminal_role '{}' v{}",
                sinks[0].name.0,
                sinks[0].version,
                topology.terminal_role.name.0,
                topology.terminal_role.version
            ),
        });
    }
    // sinks.is_empty() implies a cycle covering every role, already reported by acyclic check.
}
