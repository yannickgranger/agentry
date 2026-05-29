//! Pre-commit gates and AC verification binaries used by the coder role.
//! This is a leaf crate (no other workspace crate depends on it) whose binaries are invoked by the coder role at the pre-commit gate.

pub mod ac_verifier;
pub mod git_operator;
pub mod providers;
pub mod version;

pub use version::version;
