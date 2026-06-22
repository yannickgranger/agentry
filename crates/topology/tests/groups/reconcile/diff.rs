//! `DeclaredTopology::reconcile`: the per-role deltas converging an observed
//! fleet to the declared one.

use topology::{
    ActualTopology, DeclaredTopology, Member, MemberLifecycle, RoleCount, TopologyDiff,
};

fn member(role: &str, headcount: u32) -> Member {
    Member {
        role: role.to_string(),
        lifecycle: MemberLifecycle::Service,
        headcount,
    }
}

fn running(role: &str, count: u32) -> RoleCount {
    RoleCount {
        role: role.to_string(),
        count,
    }
}

#[test]
fn a_matching_fleet_is_converged() {
    let declared = DeclaredTopology {
        members: vec![member("redis", 1)],
    };
    let actual = ActualTopology {
        running: vec![running("redis", 1)],
    };
    let diff = declared.reconcile(&actual);
    assert!(diff.is_converged(), "got {diff:?}");
}

#[test]
fn a_short_role_is_spawned_to_its_headcount() {
    let declared = DeclaredTopology {
        members: vec![member("coder", 2)],
    };
    let actual = ActualTopology { running: vec![] };
    let diff = declared.reconcile(&actual);
    assert_eq!(
        diff,
        TopologyDiff {
            to_spawn: vec![running("coder", 2)],
            to_retire: vec![],
        }
    );
}

#[test]
fn an_over_role_is_retired_to_its_headcount() {
    let declared = DeclaredTopology {
        members: vec![member("worker", 1)],
    };
    let actual = ActualTopology {
        running: vec![running("worker", 3)],
    };
    let diff = declared.reconcile(&actual);
    assert_eq!(
        diff,
        TopologyDiff {
            to_spawn: vec![],
            to_retire: vec![running("worker", 2)],
        }
    );
}

#[test]
fn an_undeclared_role_is_retired_entirely() {
    let declared = DeclaredTopology { members: vec![] };
    let actual = ActualTopology {
        running: vec![running("ghost", 1)],
    };
    let diff = declared.reconcile(&actual);
    assert_eq!(
        diff,
        TopologyDiff {
            to_spawn: vec![],
            to_retire: vec![running("ghost", 1)],
        }
    );
}
