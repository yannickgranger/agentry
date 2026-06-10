# Shared kernel

Primitive types used across every bounded context in agentry. This is the
Shared Kernel of the DDD context map: changes here affect every downstream
context, so they require wider review. Kept intentionally small.

**Distinct from the `orchestrator-types` crate.** The Shared Kernel is
exactly the primitives below; the crate is a compilation unit that hosts
the type surface of many bounded contexts (brief lifecycle, permits,
mission, lessons, review, …) plus the pure, I/O-free algorithms that
ride with those types — the `handle` transition table
(`brief_lifecycle.md`), permit scope checking (`permits.md`), the
mission `orient`/`select` fold (`mission.md`). A stability audit that
labels the crate a "concrete shared kernel" is measuring the crate, not
this concept. Placement in the crate is adjudicated per concept, twice
over: volatile policy (lookup tables, classification maps) must not
live there (`docs/rfc/RFC-role-classification-inversion.md`), and a new
bounded context does not *default* into the crate — hosting there is an
explicit decision against the rebuild fan-out it buys (every dependent
recompiles on its churn), with a separate crate as the unmarked case
for a context whose types have few consumers. A pure algorithm
colocated with the types it operates on is canonical
(`brief_lifecycle.md`, "Crate placement is deliberate").

## Ts

UTC timestamp alias used on every event, verdict, and permit. Monotonic only
to the resolution of the system clock — never used for cryptographic nonces.

## VersionedRef

A name + monotonic version tuple pointing at a `Registry` record (role or
team). Briefs name teams by `VersionedRef`; the daemon resolves them to the
concrete `AgentRole` / `TeamTopology` at dispatch time. Version is required
so a change to a role does not retroactively alter in-flight briefs.

