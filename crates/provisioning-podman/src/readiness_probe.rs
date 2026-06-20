//! The member-readiness probe — the W2 check's I/O realisation. It executes a
//! member container's declared `ContainerProbe` against the member's address and
//! reports a `ReadinessResult`.

use async_trait::async_trait;
use provisioning::{ReadinessProbe, ReadinessResult};
use provisioning_model::ContainerProbe;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;

/// The local implementation of [`ReadinessProbe`]: it executes a member's declared
/// [`ContainerProbe`] against the member at `target` and reports a
/// [`ReadinessResult`]. An `Http { path }` probe is a `GET http://{target}{path}`
/// via `reqwest` (the `/mcp` form closes #2004 — a sidecar *up* but MCP-dead is a
/// non-success status → `Unready`); a `Tcp` probe is a bounded TCP connect; an
/// `Exec` probe is not realisable from outside the container (the model carries no
/// command) and reports `Unready`. Each attempt is bounded by the declared
/// `timeout_secs`. Stateless.
///
/// This is a **single-attempt** primitive: the declared `retries` (and any backoff)
/// is the readiness-loop's concern — the gate that composes this probe — not this
/// I/O primitive. The `target` (a `host:port`, or a `container-name:port` on the
/// unit network) is composition-derived, never hardcoded.
///
/// See `specs/concepts/provisioning.md ## MemberReadinessProbe`.
#[derive(Clone, Copy, Debug, Default)]
pub struct MemberReadinessProbe;

#[async_trait]
impl ReadinessProbe for MemberReadinessProbe {
    async fn check(&self, target: &str, declared: &ContainerProbe) -> ReadinessResult {
        match declared {
            ContainerProbe::Http {
                path, timeout_secs, ..
            } => http_ready(target, path, *timeout_secs).await,
            ContainerProbe::Tcp { timeout_secs, .. } => tcp_ready(target, *timeout_secs).await,
            ContainerProbe::Exec { .. } => ReadinessResult::Unready {
                detail: "exec readiness probe is not realisable from outside the container \
                         (the model declares no command)"
                    .to_string(),
            },
        }
    }
}

/// `GET http://{target}{path}` with a bounded timeout: a 2xx is `Ready`, any other
/// status is `Unready` (the #2004 case — reached but MCP-dead), a transport error
/// is `Unreachable`.
async fn http_ready(target: &str, path: &str, timeout_secs: u64) -> ReadinessResult {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            return ReadinessResult::Unreachable {
                detail: format!("build http client: {err}"),
            };
        }
    };
    let url = format!("http://{target}{path}");
    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => ReadinessResult::Ready,
        Ok(resp) => ReadinessResult::Unready {
            detail: format!("GET {url} returned {}", resp.status()),
        },
        Err(err) => ReadinessResult::Unreachable {
            detail: format!("GET {url}: {err}"),
        },
    }
}

/// A bounded TCP connect to `target`: a completed connect is `Ready`, a refused /
/// errored connect or a timeout is `Unreachable`.
async fn tcp_ready(target: &str, timeout_secs: u64) -> ReadinessResult {
    match timeout(
        Duration::from_secs(timeout_secs),
        TcpStream::connect(target),
    )
    .await
    {
        Ok(Ok(_stream)) => ReadinessResult::Ready,
        Ok(Err(err)) => ReadinessResult::Unreachable {
            detail: format!("TCP connect {target}: {err}"),
        },
        Err(_) => ReadinessResult::Unreachable {
            detail: format!("TCP connect {target} timed out after {timeout_secs}s"),
        },
    }
}
