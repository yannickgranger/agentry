//! `RolePrecondition` — declarative daemon-side spawn gate (issue #1000).
//!
//! A `RolePrecondition` is an optional field on `AgentRole` that the daemon
//! evaluates **against the brief's payload** at ready-set time, BEFORE
//! spawning the role's container. When the precondition is unsatisfied, the
//! daemon synthesizes a `RoleDone(Shipped)` event with
//! `cause: precondition_unsatisfied` and elides the spawn entirely — saving
//! the ~25 s of pure podman start + bundle parse + role-side
//! degrade-to-shipped path + teardown cost per affected role.
//!
//! Doctrine alignment: runtime degrade-to-shipped paths inside role binaries
//! (e.g. `ac_verifier_runner.rs:91-104`) remain as the architectural
//! backstop — `RolePrecondition` is the dispatch-time elision, not a
//! replacement for the runtime check. The verdict semantics are identical
//! either way; only the spawn cost differs.
//!
//! See `specs/concepts/registry.md ## RolePrecondition`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Spawn-time gate evaluated by the daemon against `Brief.payload`.
/// `None` (the default) means the role is always spawned when its DAG
/// inbound edges are satisfied — current pre-#1000 behaviour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RolePrecondition {
    /// Satisfied when the JSON pointer `ptr` resolves to a non-null,
    /// non-empty value in `Brief.payload`. "Non-empty" means: a non-empty
    /// array, a non-empty string, or any other non-null scalar/object.
    ///
    /// The pointer is rooted at `Brief.payload` — NOT at the
    /// `bundle.brief.payload` wrapper the role-runner sees. The daemon
    /// evaluates against the brief directly; the bundle is constructed
    /// later by the spawner.
    RequiresBundlePath { ptr: String },
}

impl RolePrecondition {
    /// True iff this precondition is satisfied against `payload`. Pure
    /// function — pinned by `crates/orchestrator-types/tests/role_precondition_test.rs`.
    #[must_use]
    pub fn is_satisfied(&self, payload: &Value) -> bool {
        match self {
            Self::RequiresBundlePath { ptr } => match payload.pointer(ptr) {
                None | Some(Value::Null) => false,
                Some(Value::Array(a)) => !a.is_empty(),
                Some(Value::String(s)) => !s.is_empty(),
                Some(_) => true,
            },
        }
    }
}
