//! Pre-commit gates and AC verification binaries used by the coder role.
//! Canonical home for the ra-query invocation helper and the callers-gate band;
//! agentry-role-runtime depends on this crate and re-imports from here.

pub mod ac_verifier;
pub mod precommit_gate;
pub mod providers;
pub mod ra_query;
pub mod version;

pub use version::version;
