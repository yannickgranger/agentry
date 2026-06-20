//! Shared, parameterized deterministic `Executor` test-double.
//!
//! `ScriptedExecutor` is the single canonical `Executor` double: the
//! captain-accept regression test (`groups/captain/captain_accept_resumes_role_chain.rs`)
//! and the #1420 pin tests (slices 2-3) drive it via a per-role `Script`.
//! It replaced the scenario-coupled `TestSpawner` in slice 1b.
//!
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout; per #1420.

use async_trait::async_trait;
use futures::FutureExt;
use orchestrator_infra::redis_io as infra_redis_io;
use orchestrator_runtime::executor::{EventStream, Executor, ExecutorError};
use orchestrator_types::{
    BriefId, DoneReason, Event, EventKind, EventVerdict, RoleSpec, RunHandle, RunOutcome,
    RunSignal, RunningCheck, Verdict, VerdictKind,
};
use redis::aio::ConnectionManager;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

/// Scripted response for one role invocation.
#[derive(Debug, PartialEq)]
pub(crate) enum ScriptedAction {
    /// Emit a `Done` trace event carrying `verdict` + `reason`, register a
    /// `RunOutcome`, and return the `RunHandle` immediately.
    EmitDone {
        verdict: EventVerdict,
        reason: Option<DoneReason>,
    },
    /// The dispatch future never resolves — parks via `std::future::pending`.
    Block,
}

/// Per-role action queue. `next_action` pops the front of each role's queue;
/// returns `Block` when the role is absent or its queue is empty.
pub(crate) struct Script {
    actions: HashMap<String, VecDeque<ScriptedAction>>,
}

impl Script {
    pub(crate) fn new(actions: HashMap<String, VecDeque<ScriptedAction>>) -> Self {
        Self { actions }
    }

    /// Pop and return the next scripted action for `role_name`.
    ///
    /// Pure — no I/O. Returns `ScriptedAction::Block` when the role is absent
    /// or its queue is empty (the "quiet double" contract).
    pub(crate) fn next_action(&mut self, role_name: &str) -> ScriptedAction {
        self.actions
            .get_mut(role_name)
            .and_then(|q| q.pop_front())
            .unwrap_or(ScriptedAction::Block)
    }
}

/// Parameterized deterministic `Executor` test-double.
///
/// On `dispatch`, records the role name + notifies waiters, appends a
/// `spawned` trace event, then consults the `Script`:
/// - `EmitDone` → appends a `Done` trace event, registers a `RunOutcome`,
///   returns the `RunHandle`.
/// - `Block` → parks the future forever via `std::future::pending`.
///
/// `#[allow(dead_code)]`: `ScriptedExecutor` is constructed in the `captain`
/// test binary (the captain-accept regression test) and the #1420 pin-test
/// binaries (slices 2-3), but NOT in the `support` binary — whose only test,
/// `script_resolution_runs_clean`, exercises the pure `Script::next_action`.
/// This shared leaf compiles into the `support` binary too, where the struct
/// has no caller, so the allow keeps that binary's `-D warnings` build clean.
#[allow(dead_code)]
pub(crate) struct ScriptedExecutor {
    spawns: Arc<Mutex<Vec<String>>>,
    conn: ConnectionManager,
    outcomes: Arc<Mutex<HashMap<String, RunOutcome>>>,
    notify: Arc<Notify>,
    script: Arc<Mutex<Script>>,
}

#[allow(dead_code)] // see ScriptedExecutor doc-comment — consumed by #1420 slice 1b
impl ScriptedExecutor {
    pub(crate) fn new(conn: ConnectionManager, script: Script) -> Self {
        Self {
            spawns: Arc::new(Mutex::new(Vec::new())),
            conn,
            outcomes: Arc::new(Mutex::new(HashMap::new())),
            notify: Arc::new(Notify::new()),
            script: Arc::new(Mutex::new(script)),
        }
    }

    pub(crate) fn spawn_log(&self) -> Arc<Mutex<Vec<String>>> {
        Arc::clone(&self.spawns)
    }

    pub(crate) fn dispatch_notify(&self) -> Arc<Notify> {
        Arc::clone(&self.notify)
    }
}

#[async_trait]
impl Executor for ScriptedExecutor {
    async fn dispatch(
        &self,
        spec: RoleSpec,
        _role: &orchestrator_types::AgentRole,
    ) -> Result<RunHandle, ExecutorError> {
        let role_name = spec.role_kind.name.0.clone();
        {
            let mut log = self.spawns.lock().expect("spawn log mutex");
            log.push(role_name.clone());
        }
        self.notify.notify_one();
        let agent_id = spec.permit.agent_id.clone();
        let mut conn = self.conn.clone();

        let spawn_event = Event::new(EventKind::Event {
            payload: serde_json::json!({
                "agent_event": "spawned",
                "brief_id": spec.brief.id.0,
                "role_name": role_name,
            }),
        });
        infra_redis_io::append_trace(&mut conn, &spec.brief.id, &agent_id, &spawn_event)
            .await
            .expect("append spawned trace");

        let action = {
            let mut script = self.script.lock().expect("script mutex");
            script.next_action(&role_name)
        };

        match action {
            ScriptedAction::EmitDone { verdict, reason } => {
                // Faithful to the real adapter: the registered RunOutcome's
                // Verdict carries `cause:<DoneReason.cause>`, which
                // outcome_processing::process_outcomes reads to detect e.g.
                // self_review_disagreed (the F6 → Walking{OperatorDecision}
                // yield). Capture the cause before `reason` moves into the
                // Done trace event.
                let cause = reason.as_ref().map(|r| r.cause.clone());
                let done = Event::new(EventKind::Done {
                    verdict,
                    refusal_count: 0,
                    reason,
                });
                infra_redis_io::append_trace(&mut conn, &spec.brief.id, &agent_id, &done)
                    .await
                    .expect("append done trace");
                let mut run_verdict =
                    Verdict::new(spec.brief.id.clone(), VerdictKind::from(verdict));
                if let Some(cause) = cause {
                    run_verdict = run_verdict.with_reason(format!("cause:{cause}"));
                }
                let handle = RunHandle {
                    brief_id: spec.brief.id.clone(),
                    agent_id: agent_id.clone(),
                    container_name: format!("test-{role_name}"),
                };
                self.outcomes.lock().expect("outcomes mutex").insert(
                    agent_id,
                    RunOutcome {
                        handle: handle.clone(),
                        verdict: run_verdict,
                    },
                );
                Ok(handle)
            }
            ScriptedAction::Block => {
                std::future::pending::<()>().await;
                unreachable!()
            }
        }
    }

    fn events(&self, handle: &RunHandle) -> EventStream {
        let mut conn = self.conn.clone();
        let stream_key = format!("agentry:brief:{}:trace", handle.brief_id.0);
        let want_agent = handle.agent_id.clone();
        let fut = async move {
            let reply: redis::RedisResult<redis::streams::StreamRangeReply> = redis::cmd("XRANGE")
                .arg(&stream_key)
                .arg("-")
                .arg("+")
                .query_async(&mut conn)
                .await;
            let events: Vec<Event> = match reply {
                Ok(reply) => {
                    let mut out = Vec::with_capacity(reply.ids.len());
                    for entry in reply.ids {
                        let entry_agent = entry
                            .map
                            .get("agent")
                            .and_then(infra_redis_io::redis_value_as_str)
                            .unwrap_or_default();
                        if entry_agent != want_agent {
                            continue;
                        }
                        let Some(body) = entry
                            .map
                            .get("event")
                            .and_then(infra_redis_io::redis_value_as_str)
                        else {
                            continue;
                        };
                        if let Ok(ev) = serde_json::from_str::<Event>(&body) {
                            out.push(ev);
                        }
                    }
                    out
                }
                Err(_) => Vec::new(),
            };
            futures::stream::iter(events)
        };
        Box::pin(fut.flatten_stream())
    }

    async fn signal(&self, _handle: &RunHandle, _sig: RunSignal) -> Result<(), ExecutorError> {
        Ok(())
    }

    async fn await_outcome(&self, handle: &RunHandle) -> Result<RunOutcome, ExecutorError> {
        Ok(self
            .outcomes
            .lock()
            .expect("outcomes mutex")
            .get(&handle.agent_id)
            .cloned()
            .expect("stored outcome for handle"))
    }

    async fn observe(&self, handle: &RunHandle) -> RunningCheck {
        // Faithful to the in-memory model: the probe itself always runs cleanly
        // (no real `podman ps`), and a run whose terminal outcome was already
        // recorded has exited (`listed: false` — Gone); one still in flight is
        // in the running set (`listed: true`). Ties the reading to prior calls.
        let listed = !self
            .outcomes
            .lock()
            .expect("outcomes mutex")
            .contains_key(&handle.agent_id);
        RunningCheck {
            spawned: true,
            exit_success: true,
            listed,
        }
    }

    async fn list_runs(&self, scope: Option<&BriefId>) -> Vec<RunHandle> {
        // Faithful: the running set is the runs this double has dispatched
        // (recorded by handle), filtered to `scope` when a brief is named —
        // ties the enumeration to prior `dispatch` calls, not a fixed list.
        self.outcomes
            .lock()
            .expect("outcomes mutex")
            .values()
            .map(|o| o.handle.clone())
            .filter(|h| scope.is_none_or(|b| &h.brief_id == b))
            .collect()
    }
}

/// Behaviour anchor: script-resolution logic is pure and correct.
///
/// - First `next_action("coder")` yields `EmitDone(Failed, None)`.
/// - Second `next_action("coder")` yields `Block` (queue drained).
/// - `next_action("reviewer")` yields `Block` (absent role).
///
/// No Redis, no async, no `#[ignore]` — runs in the verifier tier with zero
/// infrastructure.
#[test]
fn script_resolution_runs_clean() {
    let mut actions = HashMap::new();
    actions.insert(
        "coder".to_string(),
        VecDeque::from([ScriptedAction::EmitDone {
            verdict: EventVerdict::Failed,
            reason: None,
        }]),
    );
    let mut script = Script::new(actions);

    let first = script.next_action("coder");
    assert!(
        matches!(
            first,
            ScriptedAction::EmitDone {
                verdict: EventVerdict::Failed,
                reason: None,
            }
        ),
        "first action for 'coder' should be EmitDone(Failed, None), got: {first:?}",
    );

    let second = script.next_action("coder");
    assert!(
        matches!(second, ScriptedAction::Block),
        "second action for 'coder' should be Block (queue drained), got: {second:?}",
    );

    let reviewer = script.next_action("reviewer");
    assert!(
        matches!(reviewer, ScriptedAction::Block),
        "action for absent role 'reviewer' should be Block, got: {reviewer:?}",
    );
}
