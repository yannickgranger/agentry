# Refactor envelope

The bounded context that owns *cfdb-diff-based relocation verification* in
`quality-fast`. Given a cfdb diff (the set of added, removed, and changed
nodes produced by a code move) and a manifest of function names expected to
be relocated, `certify_relocation` asserts that every function removed from
the old location appears as added at the new location — and vice versa.
A clean verdict means the relocation preserved the public fn surface; a
breach means something was dropped or introduced outside the manifest.

Distinct from `reviewer_fence.md ## FenceKind` — that context owns
ra-query-backed deterministic gates on metrics (complexity, unwraps, clones).
This context owns cfdb-diff-backed structural verification that a named set
of fns moved without gain or loss.

## CfdbDiff

The top-level deserialization target for a cfdb diff JSON payload. Carries
three node lists:

- `added` — nodes present after the change but not before.
- `removed` — nodes present before the change but not after.
- `changed` — nodes present in both states with modified properties.

## DiffNode

One entry in a `CfdbDiff` list. Wraps a single `NodeEnvelope`; the envelope
holds all label and property data needed for envelope verification.

## NodeEnvelope

The label + props pair for a cfdb graph node. `label` is the Neo4j-style
node label (e.g. `"Item"`). `props` holds the typed property fields used by
`certify_relocation`.

## NodeProps

The property bag deserialized from a cfdb node. All fields are optional
because different node labels carry different properties:

- `name` — the bare identifier (used for fn-name matching).
- `qname` — the fully-qualified name (`crate::mod::name`).
- `kind` — the item kind string (`"fn"`, `"struct"`, etc.).
- `file` — the source file path.

## RelocationManifest

The caller-supplied specification of which fns are expected to move. Contains
`fns`, a list of bare function names that should appear as both removed (old
location) and added (new location) in the cfdb diff.

## EnvelopeBreach

One deviation from the expected relocation. Two variants:

- `RemovedOnly(name)` — a fn disappeared from the old location but was never
  added anywhere (dropped, not moved).
- `AddedOnly(name)` — a fn appeared at the new location but was never removed
  from the old location (duplicated, not moved).

## EnvelopeVerdict

The result of `certify_relocation`. Two variants:

- `Clean` — every fn in the diff matches the manifest; no breaches.
- `OutOfEnvelope(breaches)` — one or more `EnvelopeBreach`es were found; the
  relocation did not preserve the fn surface.
