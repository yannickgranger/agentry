# Image

The Image bounded context (`RFC-unifying-iac` §4): produce the pinned image a
member references. An independent hexagon — it owns the build port and the build
outcome; the build backend is an adapter behind the port. Its invariant: a binary
that cannot link in the target never reaches a pinned image — a failed link/smoke
check yields a refusal, not an install.

## ImageBuilder

The image-build port. Builds the image the builder is configured for and yields an
outcome — a pinned reference or a smoke refusal — or an error if the build could
not run to a verdict. Object-safe, held by a composition root as a trait object;
adapters live behind it.

## ImageBuildOutcome

The result of a build. Either the image built and is pinned to an immutable digest
reference a member may declare, or its contents failed the link/smoke check and
nothing is pinned — the invariant that an unlinkable binary is never installed.

## ImageBuildError

Why a build could not run to a verdict — distinct from a smoke refusal, which is a
valid outcome: the build backend could not be launched or exited before a verdict.
A consumer matches it and reacts.
