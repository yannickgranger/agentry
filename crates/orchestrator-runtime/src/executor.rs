//! Executor port — relocated to the `orchestrator-types` kernel
//! (RFC-provisioning §3.5 / §11 P-Executor) so the provisioning engine imports
//! it from the kernel, never from this crate. Re-exported here so in-crate
//! consumers (`crate::executor::{Executor, EventStream, ExecutorError}`) keep
//! resolving. The podman adapter `LocalPodmanExecutor` and the spawner tree it
//! drives moved to the `execution-podman` crate (the §722-S3 keystone); only
//! the composition root names `execution_podman::LocalPodmanExecutor`.

pub use orchestrator_types::{EventStream, Executor, ExecutorError};
