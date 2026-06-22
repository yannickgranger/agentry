# Secret

The Secret bounded context (`RFC-unifying-iac` §4): resolve a member's substrate
secret and hand it across the boundary only in redacted form — never as a bare
value. An independent hexagon — it owns the resolution port, the redaction
carrier, and the typed failure vocabulary; the backing stores (a file, a
keepassxc database) are adapters wired behind the port at a composition root.
Other hexagons consume a resolved secret; none reaches around the port to a
backend.

The one secret consumed inside substrate creation today is the state-redis
password the `requires_auth` instance demands. The committed `SubstrateSpec`
declares only `requires_auth` — a flag, never the value (a literal password in a
manifest is a credential in git). The value is resolved here at apply time from a
backend on the deployed host, never from the manifest and never from the daemon's
`Config` (the dependency-direction fence forbids the `orchestrator-infra` edge).
The port admits any backend — file, keepassxc, and later sops / vault / TPM —
without a hexagon change.

**Distinct from `SecretResolver`** (`specs/drafts/secret_resolver.md`, the
orphaned pre-IaC-pivot draft). Both ultimately read a credential, but
`SecretResolver` is *per-brief dispatch-time* injection into runner containers —
its context carries `target_repo`, `workspace_root`, and the role's passthru env
— and is owned by Configuration / `orchestrator-infra`. The Secret hexagon is
*apply-time substrate creation* — no `target_repo`, no workspace, no brief; a
configured source in, a `RedactedPassword` out. Different caller, input,
lifecycle, and owning context. The homonym is named so it is not filed as a
split-brain.

## SecretSource

The apply-time secret-resolution port. Resolves the member secret the source is
configured for, yielding a `RedactedPassword` for the secret, or a `SecretError`
naming why resolution failed. It is synchronous — resolution is a one-shot at
apply time, not a hot-path I/O loop — and object-safe: the composition root picks
the adapter per deployment and holds it as a trait object. Its invariant: a
resolved secret leaves this port only inside a redacted carrier, never as a bare
value. The hexagon owns the port plus the `RedactedPassword` / `SecretError`
contract; the adapters are owned beside it (`FileSource`, `KeepassxcSecretSource`).

## RedactedPassword

The in-memory carrier of a resolved secret — a newtype over the secret string
that zeroizes its buffer on drop and carries a **hand-written** redacting `Debug`
(not a derive, not a convention) so the value can never reach a log or a panic
message through `{:?}`. `expose` returns the underlying token for the one
legitimate consumer (the create-side writing it into the redis auth surface); the
type has no other access path, does not derive `Clone`, and no struct that holds
it may derive `Debug`. The adapters apply the canonical trim (whitespace-trimmed)
before constructing it, so the create-side token and the connect-side `Config`
percent-encoding derive from the byte-identical string. A value object of the
Secret hexagon.

## SecretError

Why an apply-time secret resolution failed — a rich error, never an opaque string
or a bare `io::Error`: `NotFound` (no secret at the configured location),
`PermissionsTooOpen` (the backing file's mode is anything other than 0600 — the
refusal carries the path + the observed mode + a `chmod 600` remediation,
mirroring `load_signing_key`'s refusal), `Empty` (the resolved value was blank
after trimming), `Io` (an underlying read failed), and `Backend` (a backend
command failed — `keepassxc-cli` could not be launched, exited non-zero, or
returned non-UTF-8 output). The variant is what makes a resolution failure an
actionable, located state — the apply surfaces the path and a remediation rather
than silently creating a password-less instance. A value object of the Secret
hexagon.

## FileSource

The `SecretSource` adapter that reads the secret from a caller-supplied file path
— today's `--redis-password-file`. It stats the file and **refuses** any mode
other than 0600 (a `PermissionsTooOpen` carrying the observed mode + a `chmod
600` remediation, mirroring `orchestrator-infra`'s signing-key refusal — the
adapter re-implements the pattern rather than depending on that crate, the
dependency-direction fence), reads the contents, applies the canonical trim, and
returns a `RedactedPassword` (or `NotFound` / `Empty` / `Io`). Because the file
is a bare bearer credential, its 0600 + not-in-git status is its entire lock.

## KeepassxcSecretSource

The `SecretSource` adapter that resolves the secret from a keepassxc database
unlocked by a key-file alone — the **single fenced `keepassxc-cli` call site**
(one cfdb ban rule, mirroring the podman-literal fence: the literal is permitted
only in this adapter's file and banned everywhere else in production source). It
shells `keepassxc-cli show` with `--no-password --key-file <key> --attributes
Password <db> <entry>` — the paths + entry name ride on argv (non-secret) and the
password value returns on **stdout**, into a buffer the adapter **zeroizes after
extraction**. It stats both the key-file and the kdbx and refuses either looser
than 0600 (reusing `FileSource`'s owner-only enforcement) — because
`--no-password --key-file` unlocks the kdbx by the **key-file alone**, the
key-file is a bare bearer credential whose 0600 + not-in-git status is the entire
lock. A non-zero exit (or a launch failure, or non-UTF-8 output) is a `Backend`
error carrying the cause; an empty value is `Empty`. Brand-agnostic: keepassxc is
one adapter; the port admits sops / vault / TPM without a hexagon change.
