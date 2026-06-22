# Secret

The Secret bounded context (`RFC-unifying-iac` §4): resolve a member's substrate
secret and hand it across the boundary only in redacted form — never as a bare
value. An independent hexagon — it owns the resolution port and the redaction
carrier; the backing stores (keepassxc, a file) are adapters wired behind the
port at a composition root. Other hexagons consume a resolved secret; none
reaches around the port to a backend.

Distinct from `SecretResolver` (`specs/drafts/secret_resolver.md`) — the
per-brief, dispatch-time secret injection owned by Configuration. This context is
the apply-time resolution of a member's substrate secret: a different caller, a
different moment, a different owner.

## SecretStore

The apply-time resolution port. Resolves the member secret the store is
configured for, yielding a redacted carrier or a typed failure naming why it
could not. The port is synchronous — a one-shot at apply time — and object-safe,
held by a composition root as a trait object. Its invariant: a resolved secret
leaves this port only inside a redacted carrier, never as a bare value.

## RedactedSecret

The carrier of a resolved secret, shaped so the value cannot escape by accident.
It zeroizes its buffer when dropped and renders only a redacted placeholder when
formatted for debugging, so the secret cannot reach a log or a panic message. It
offers exactly one read path — a deliberate exposure for the single legitimate
consumer that writes the value into the substrate — and is neither cloneable nor
embeddable in a debug-derived type.

## SecretResolveError

Why an apply-time resolution failed, as a rich matchable value rather than an
opaque string: the secret was absent at the configured location; a backing file
was looser than owner-only (carrying the path and observed mode for an actionable
remediation); the resolved value was blank; an underlying read failed; or the
backend resolver command failed. A consumer matches the variant and reacts.

## FileSecretStore

A file-backed `SecretStore` adapter: the secret is the trimmed contents of a
single owner-only file. It refuses any file looser than mode `0600` (a bare
bearer credential must be owner-only), reports an absent file and a blank file as
the matching typed failures, and otherwise yields the token in a redacted
carrier. The host adapter for an operator-managed secret file, behind the port.
