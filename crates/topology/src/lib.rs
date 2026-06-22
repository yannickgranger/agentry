//! The Topology core (`RFC-unifying-iac` §4): the declared fleet as data. A member
//! is a role kept at a headcount under a lifecycle. See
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
