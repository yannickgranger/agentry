//! `provisioning-cli` — the standalone Provisioning verify CLI (RFC deliverable
//! #2): the pure substrate bootstraps and self-verifies in isolation, no daemon
//! and no briefs. This crate is the composition root — it wires the
//! `provisioning-podman` adapters into the engine's `run_battery` and maps the
//! resulting `ProvisionVerdict` to a human report and a process exit code.
//!
//! The binary lives in `main.rs`; the verdict-rendering and exit-code mapping
//! are factored into `report` so they can be unit-tested without spawning a
//! process or touching real infrastructure. See
//! `specs/concepts/provisioning.md ## ProvisionVerdict` and
//! `docs/rfc/RFC-provisioning-bounded-context.md` §6 / §9.

#![forbid(unsafe_code)]

mod bake;
mod report;
mod secret_source;
mod up;
pub use bake::{bake_exit_code, render_bake};
pub use report::{exit_code, render};
pub use secret_source::resolve_secret_source;
pub use up::{converge_exit_code, render_converge};
