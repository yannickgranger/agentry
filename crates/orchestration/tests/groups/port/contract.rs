//! The `Orchestrator` port: object-safe behind `&dyn`, observes the fleet, and
//! records the spawn / retire intents it is given.

use std::cell::RefCell;

use orchestration::{Orchestrator, OrchestratorError};
use topology::{ActualTopology, Member, MemberLifecycle, RoleCount};

struct FakeOrchestrator {
    running: Vec<RoleCount>,
    intents: RefCell<Vec<String>>,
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

#[test]
fn observes_the_running_fleet_behind_dyn() {
    let orchestrator = FakeOrchestrator {
        running: vec![RoleCount {
            role: "redis".to_string(),
            count: 1,
        }],
        intents: RefCell::new(vec![]),
    };
    let port: &dyn Orchestrator = &orchestrator;
    let actual = port.observe().expect("observes");
    assert_eq!(
        actual.running,
        vec![RoleCount {
            role: "redis".to_string(),
            count: 1,
        }]
    );
}

#[test]
fn records_the_spawn_and_retire_intents() {
    let orchestrator = FakeOrchestrator {
        running: vec![],
        intents: RefCell::new(vec![]),
    };
    let member = Member {
        role: "coder".to_string(),
        lifecycle: MemberLifecycle::PerBrief,
        headcount: 2,
    };
    {
        let port: &dyn Orchestrator = &orchestrator;
        port.spawn(&member, 2).expect("spawns");
        port.retire("ghost", 1).expect("retires");
    }
    assert_eq!(
        *orchestrator.intents.borrow(),
        vec!["spawn coder x2".to_string(), "retire ghost x1".to_string()]
    );
}
