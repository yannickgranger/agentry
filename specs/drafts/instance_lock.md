# Draft: InstanceLock — promotes into orchestration.md with its realizing type (#1862)

Pre-authored heading for the slice realizing
`INV-orchestration-single-daemon-instance` (orchestration.md
`#### Operational invariants`). The realizing brief promotes this H2 into
`specs/concepts/orchestration.md` in the same PR as the new top-level pub
type, per the heading ⟷ pub-type hard coupling in `specs/dialect.md`.

## InstanceLock

The RAII guard realizing `INV-orchestration-single-daemon-instance`.
Acquiring it takes the daemon's exclusive instance claim; holding it IS the
right to be the engagement's single orchestratord. Release is tied to
process lifetime — the operating system drops the underlying exclusive
claim when the holding process exits, cleanly or not — never to clean
shutdown alone, so a crashed daemon cannot brick the next boot. Acquisition
failure distinguishes "already held" (a live daemon owns the engagement —
the caller aborts startup with a configuration error naming the holder)
from environmental failure (state directory missing or unwritable).
Constructed in the composition root (`bin/orchestratord.rs`) BEFORE the
daemon's first side effect (the Redis connection and the
`build_provenance` marker write — a doomed second daemon must not
overwrite the live daemon's marker); the daemon library never constructs
it (the `DaemonAdapters` cleavage: process- and filesystem-level concerns
belong to the composition root).
