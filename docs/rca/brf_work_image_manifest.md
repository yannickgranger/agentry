# A pure declarative value object with a deferred consumer cannot pass the fleet's dead-pub callers gate.

`brf_work_image_manifest_v1` + `v2` — both failed `cause:pre_commit_callers_gate_failed`.

## Proof
v1 (ImageManifest standalone) and v2 (ImageManifest + `SubstrateSpec.images:
Vec<ImageManifest>`) BOTH failed the coder pre-commit dead-pub gate with zero
callers on `ImageManifest` — the same blocker, 2nd strike.

## Structural truth
`coder-precommit/src/precommit_gate.rs::parse_new_pub_items` flags any new
top-level `pub struct/enum/...` and resolves its caller count via `ra-query
callers`. ra-query counts **construction / call sites** — NOT field-type
references (`SubstrateSpec.images` did not count) and NOT serde deserialisation.
The gate exempts only **relocations** (added+removed same item — why the #2090
PackageManager donation passed) and `pub(crate)`. There is **no `#[doc(hidden)]`
exemption** (the parser ignores attributes; the `brief-anchors.md` hatch does not
apply to this gate — `meta_captain_dispatcher` is a *called* `pub fn`). A pure
declarative value object whose only real consumer (the bake pipeline) is
RFC-deferred (§15.3) has no production construction caller and cannot pass.

## Fix
Captain-direct hand-code (failure-analysis step 4 — the fleet cannot resolve it
inside a feature brief). The dead-pub gate is a *coder* gate; CI
(graph-specs / clippy / arch-check) accepts a field-referenced public-API model
type. ImageManifest + `SubstrateSpec.images` land hand-coded here.

## Prevention
A new pub **value-object** type with a deferred consumer is NOT fleet-brief-able:
hand-code it, or bundle it in the same brief that first **constructs** it (not
merely field-references it). Field-refs and serde do not satisfy `ra-query
callers`. Add to the pre-dispatch checklist before dispatching any new-pub-type
brief.
