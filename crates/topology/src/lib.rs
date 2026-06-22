//! The Topology core (`RFC-unifying-iac` §4): the declared fleet as data, and the
//! reconcile diff that converges the running fleet toward it. See
//! `specs/concepts/topology.md`.

/// How a member's instances are kept — a hint on the one reconcile mechanism
/// (`RFC-unifying-iac` §16), not a process. See
/// `specs/concepts/topology.md ## MemberLifecycle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberLifecycle {
    /// Long-running; kept alive.
    Service,
    /// Run once; not re-dispatched.
    PerBrief,
    /// On exit, re-dispatch a context-carrying successor.
    ContextBounded,
}

/// A declared member of the fleet: a role kept at a headcount under a lifecycle.
/// The unit the topology declares and the reconcile mechanism converges toward.
/// Plain declared data, not behaviour. See `specs/concepts/topology.md ## Member`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The role this member runs.
    pub role: String,
    /// How its instances are kept.
    pub lifecycle: MemberLifecycle,
    /// How many instances are declared.
    pub headcount: u32,
}

/// A role paired with a count of its instances — the observed running count of a
/// role, and the per-role delta a reconcile diff carries. See
/// `specs/concepts/topology.md ## RoleCount`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleCount {
    /// The role.
    pub role: String,
    /// How many instances.
    pub count: u32,
}

/// The declared fleet: the set of members the reconcile mechanism converges
/// toward. See `specs/concepts/topology.md ## DeclaredTopology`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredTopology {
    /// The members the fleet declares.
    pub members: Vec<Member>,
}

/// The observed fleet: the running count per role, as seen by an orchestrator.
/// See `specs/concepts/topology.md ## ActualTopology`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActualTopology {
    /// The running count of each observed role.
    pub running: Vec<RoleCount>,
}

/// The reconcile verdict: the per-role deltas that converge the observed fleet to
/// the declared one — roles short of their headcount to spawn, and roles over it
/// (or undeclared) to retire. Converged when both are empty. See
/// `specs/concepts/topology.md ## TopologyDiff`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyDiff {
    /// Roles short of their declared headcount, by shortfall.
    pub to_spawn: Vec<RoleCount>,
    /// Roles over their declared headcount (or undeclared), by excess.
    pub to_retire: Vec<RoleCount>,
}

impl TopologyDiff {
    /// The observed fleet already matches the declared one — nothing to do.
    #[must_use]
    pub fn is_converged(&self) -> bool {
        self.to_spawn.is_empty() && self.to_retire.is_empty()
    }
}

impl ActualTopology {
    fn running_count(&self, role: &str) -> u32 {
        self.running
            .iter()
            .find(|observed| observed.role == role)
            .map_or(0, |observed| observed.count)
    }
}

impl DeclaredTopology {
    /// Diff the declared fleet against an observed one: the deltas that converge
    /// the running fleet toward what is declared. Pure — no I/O.
    #[must_use]
    pub fn reconcile(&self, actual: &ActualTopology) -> TopologyDiff {
        let mut to_spawn = Vec::new();
        let mut to_retire = Vec::new();

        for member in &self.members {
            let running = actual.running_count(&member.role);
            if member.headcount > running {
                to_spawn.push(RoleCount {
                    role: member.role.clone(),
                    count: member.headcount - running,
                });
            } else if running > member.headcount {
                to_retire.push(RoleCount {
                    role: member.role.clone(),
                    count: running - member.headcount,
                });
            }
        }

        for observed in &actual.running {
            let declared = self.members.iter().any(|m| m.role == observed.role);
            if !declared {
                to_retire.push(observed.clone());
            }
        }

        TopologyDiff {
            to_spawn,
            to_retire,
        }
    }
}
