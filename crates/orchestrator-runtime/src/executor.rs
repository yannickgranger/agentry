//! Executor port — relocated to the `orchestrator-types` kernel
//! (RFC-provisioning §3.5 / §11 P-Executor) so the provisioning engine imports
//! it from the kernel, never from this crate. Re-exported here so in-crate
//! consumers (`crate::executor::{Executor, EventStream, ExecutorError}`) keep
//! resolving. The podman adapter `LocalPodmanExecutor` still lives here; it
//! moves to `provisioning-podman` in Phase 2.

pub mod localpodman;
pub use localpodman::LocalPodmanExecutor;

pub use orchestrator_types::{EventStream, Executor, ExecutorError};
