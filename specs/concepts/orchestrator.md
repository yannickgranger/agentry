# Orchestrator

The Orchestrator bounded context (`RFC-unifying-iac` §4): the backend-agnostic seam
the topology converges through. It owns the orchestrator port — observe the running
fleet, issue spawn and retire intents over its members — and nothing
backend-specific. Podman, Nomad, k8s are adapters behind it.

Distinct from `Orchestration` (`specs/concepts/orchestration.md`) — the
brief-orchestration context (sequencing, dispatch-on-landing, instance locking).
This context is the fleet seam: realizing a declared topology against a backend.

## Orchestrator

The backend-agnostic fleet port. Observes the running fleet as an actual topology,
and accepts spawn and retire intents over its members — the deltas a reconcile diff
produces. Object-safe, held by a composition root as a trait object; a different
backend consuming the same member changes nothing here.

## OrchestratorError

Why an orchestrator intent could not be carried out — a rich failure rather than a
bare bool: the backend could not carry out the intent. A consumer matches it and
reacts.
