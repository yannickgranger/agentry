//! `TopologyReconciler::converge`: observe -> diff -> issue the spawn / retire
//! intents, against a fake orchestrator that records what it was asked to do.

use std::cell::RefCell;

use orchestration::{Orchestrator, OrchestratorError};
use reconcile::TopologyReconciler;
use topology::{ActualTopology, DeclaredTopology, Member, MemberLifecycle, RoleCount};

struct FakeOrchestrator {
    running: Vec<RoleCount>,
    intents: RefCell<Vec<String>>,
}

impl FakeOrchestrator {
    fn observing(running: Vec<RoleCount>) -> Self {
        Self {
            running,
            intents: RefCell::new(vec![]),
        }
    }
}

impl Orchestrator for FakeOrchestrator {
    fn observe(&self) -> Result<ActualTopology, OrchestratorError> {
        Ok(ActualTopology {
            running: self.running.clone(),
        })
    }

    fn spawn(&self, member: &Member, count: u32) -> Result<(), OrchestratorError> {
        self.intents
            .borrow_mut()
            .push(format!("spawn {} x{count}", member.role));
        Ok(())
    }

    fn retire(&self, role: &str, count: u32) -> Result<(), OrchestratorError> {
        self.intents
            .borrow_mut()
            .push(format!("retire {role} x{count}"));
        Ok(())
    }
}

fn member(role: &str, headcount: u32) -> Member {
    Member {
        role: role.to_string(),
        lifecycle: MemberLifecycle::Service,
        headcount,
    }
}

#[test]
fn a_matching_fleet_issues_no_intents() {
    let orchestrator = FakeOrchestrator::observing(vec![RoleCount {
        role: "redis".to_string(),
        count: 1,
    }]);
    let declared = DeclaredTopology {
        members: vec![member("redis", 1)],
    };
    let report = TopologyReconciler::new(&orchestrator)
        .converge(&declared)
        .expect("converges");
    assert!(report.diff.is_converged());
    assert!(orchestrator.intents.borrow().is_empty());
}

#[test]
fn a_short_role_is_spawned() {
    let orchestrator = FakeOrchestrator::observing(vec![]);
    let declared = DeclaredTopology {
        members: vec![member("coder", 2)],
    };
    TopologyReconciler::new(&orchestrator)
        .converge(&declared)
        .expect("converges");
    assert_eq!(
        *orchestrator.intents.borrow(),
        vec!["spawn coder x2".to_string()]
    );
}

#[test]
fn an_over_role_is_retired() {
    let orchestrator = FakeOrchestrator::observing(vec![RoleCount {
        role: "worker".to_string(),
        count: 3,
    }]);
    let declared = DeclaredTopology {
        members: vec![member("worker", 1)],
    };
    TopologyReconciler::new(&orchestrator)
        .converge(&declared)
        .expect("converges");
    assert_eq!(
        *orchestrator.intents.borrow(),
        vec!["retire worker x2".to_string()]
    );
}
