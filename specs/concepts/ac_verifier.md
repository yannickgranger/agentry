# AC verifier

The bounded context that owns the *AC verification verdict model* — the
load-bearing semantics behind the ac-verifier role family: what stdin
shape its binaries read, what verdict they produce, what shape each
failed acceptance criterion takes on the way out, and the policy that
governs every error path. Distinct from `registry.md` (which owns the
*role catalog* — what an `AgentRole` is and which agents the registry
knows about) and from `agent_contract.md` (which owns the *agent stdout
protocol* — `DoneGuard`, `EventVerdict`, `ReviewFinding`): this spec
owns only the verifier-internal verdict model and the degrade-open
contract that binds it together.

The runtime lives in `coder_precommit::ac_verifier` (the pure-logic
core) and `coder_precommit::providers` (the LLM-backed strategies). It
is exercised by four sibling binaries — `ac-verifier-claude`,
`ac-verifier-gemini`, `ac-verifier-grok`, `ac-verifier-mistral` — each
of which decodes its provider's response into the common `Outcome` and
writes the result to stdout for the role's bash adapter to translate
into the wire protocol owned by `agent_contract.md`.

The `AcVerifierProvider` trait that selects which LLM backs a given
verifier binary is owned by `registry.md ## AcVerifierProvider` — the
trait is the registry's *published-language* port into this context.
Provider implementations (`ClaudeProvider`, `GeminiProvider`,
`GrokProvider`, `MistralProvider`) are also owned by `registry.md`
(they sit alongside the trait as the role-registry-adjacent surface).
This spec consumes them as collaborators and owns only the verdict
model the verifier core produces from a provider's raw response.

#### Degrade-open contract

Every error path in the verifier core resolves to `Outcome::Shipped`,
never to a failed exit. Missing or empty acceptance-criteria list,
provider I/O error, malformed-JSON response from the provider, and
schema-mismatched response all degrade to `Shipped` rather than
blocking the brief. The architectural rationale is that
`reviewer-claude-agentry` is the canonical correctness backstop for
the pipeline — the ac-verifier is a *cheap upstream filter* whose
job is to surface clear AC violations early, not to be the final
gate. A flaky LLM call or a transient network blip on the verifier
must never strand a brief that the reviewer would otherwise pass.

The contract is enforced by the verifier core's match arms (each
`Err` and each `None` short-circuits to `Shipped`); the binaries do
not add their own retry or error-translation layers. Drift on this
policy would invert the role's blast radius — a provider outage
would start failing briefs instead of passing them through to the
reviewer — so the policy is load-bearing, not a convenience.

#### System-prompt contract

The verifier core ships a single fixed system prompt that pins the
verdict vocabulary the providers must produce: a strict-JSON object
of the shape `{"verdicts":[{"ac":"<text>","verdict":"passed|failed|uncertain","evidence":"<short>"}, ...]}`,
no prose, no markdown, no fences. The prompt also pins the policy:
`failed` is a hard blocker, `passed` is clearly met, `uncertain` is
non-blocking. Only `failed` verdicts produce findings; `uncertain`
is treated as non-blocking so the verifier never escalates ambiguity
into a rework.

Two consequences flow from this. First, the system prompt is part
of the verifier's contract surface, not an implementation detail —
changing it changes which provider responses parse cleanly and what
the `Rework` set contains, so changes belong in this spec's history.
Second, the providers MUST be steered toward this exact vocabulary;
divergent verdict tokens (`fail`, `block`, `met`) fail JSON-schema
match and degrade-open to `Shipped` via the policy above, which
silently lowers the verifier's blast radius. The conceptual prompt
contract lives here; the literal const string lives in
`coder_precommit::ac_verifier::SYSTEM_PROMPT` and is not duplicated
in this spec.

#### Provider response fence

The verifier core accepts the provider's raw response after a
single normalisation step: leading ``` ```json `` or ``` ``` `` fences are
stripped if present, and trailing fences are stripped if matched.
This is a tolerance for providers that wrap JSON in markdown fences
despite the system-prompt instruction; the tolerance is bounded
(only the outer pair, only at the trimmed boundary) so a partially
fenced response that violates the strict-JSON contract still
degrades-open via the JSON-parse arm. The fence-stripper is a
private helper of the verifier core, not part of the contract
surface.

#### Behavior-anchor mode

The runner's behavior mode (`--mode behavior`, the
`behavior-anchor-verifier` role) judges the prose `behavior`
descriptions of the contract's `Behavior` anchors against the diff,
instead of `payload.acceptance_criteria`. Behavior anchors are
pass-through at daemon intake by design (bootstrap briefs on
greenfield target repos have no cfdb/spec surface to anchor on), so
in topologies whose only anchor gate is this role, behavior mode is
**load-bearing, not a cheap upstream filter** — the degrade-open
rationale above (reviewer-claude as canonical backstop) does not
transfer to anchors that no downstream role re-checks.

Two contract rules follow:

1. **Test-evidence predicate (mechanical, pre-LLM).** A behavior
   description that names a test as its evidence (prose of the form
   "a test asserts / a test invokes / an integration test covers")
   is satisfiable only by a diff that touches at least one test
   surface (a file under a `tests/` directory, or a test-named file
   per the target repo's conventions). When the predicate finds no
   test surface in the diff, the anchor verdicts `failed` with a
   finding naming the anchor id — without consulting the provider.
   This is a structural fence, not an LLM judgment: the incident
   class it retires (issue #1945) is a provider passing a no-test
   diff against test-describing anchors in a six-second call.
2. **Verified and degraded outcomes are distinguishable in the
   trace.** Behavior mode emits one trace event per anchor (anchor
   id → passed / failed / uncertain, plus a one-line motive), and a
   terminal event stating whether the verdict was produced by
   judgment or by the degrade-open contract (provider error, parse
   error, schema mismatch). A silent `Shipped` caused by a substrate
   error is indistinguishable from a real pass on the trace stream —
   that observability gap is what let the incident verdict pass
   unexamined. Degrade-open still resolves to `Shipped` (the policy
   above is unchanged); it must simply be *visible* as degrade-open.

## Input

The JSON shape the ac-verifier binary reads on stdin:
`acceptance_criteria` (`Option<Vec<String>>`), `diff` (raw
unified-diff text), and `verb_body` (the brief's verb body). Built by
the role's bash script from the startup bundle's `brief.payload` plus
a fresh `git diff origin/<base_branch>..HEAD`. The `Option` on
`acceptance_criteria` is load-bearing: a `None` or empty-`Vec` value
short-circuits the verifier to `Outcome::Shipped` per the
degrade-open contract above, so the brief flows through to the
reviewer without paying for an LLM call.

## Outcome

The terminal value of an ac-verifier run. Two variants:

- `Shipped` — emitted when all ACs passed, when the AC list was
  empty/missing, OR when any error path tripped the degrade-open
  contract (provider error, parse error, schema mismatch).
- `Rework { findings: Vec<Finding> }` — emitted when at least one AC
  carried a `failed` verdict in the provider's response. The findings
  vector carries one entry per failed AC.

The role's bash adapter maps `Shipped → emit_done "shipped"` and
`Rework → emit_finding_model + emit_done "rework_needed"` against the
`agent_contract.md` wire protocol. The mapping is one-way — the
verifier core never observes the wire form — so this enum is the
verifier context's terminal vocabulary.

## Finding

A single failed-AC record produced by the verifier core. Fields:
`severity` (always the literal `"blocker"`), `category` (always the
literal `"ac-violation"`), `message` (the AC text plus the
provider's evidence string, formatted as
`"AC not met: <ac> — evidence: <evidence>"`). The fixed `severity`
and `category` reflect that a failed AC is, by construction, a
blocking AC violation — no other verdict reaches this constructor.

**Distinct from `review::ReviewFinding`.** The ac-verifier `Finding`
is a flat stdout wire-DTO with three fields only — no `origin`, no
`file`, no `line`, no `suggested_fix`. The role's bash adapter maps
each `Finding` into the structured `ReviewFinding` event the daemon
ingests via `emit_finding_model`, supplying the missing fields from
the role context. The distinction is the wire shape, not a
dependency-avoidance measure — `coder-precommit/Cargo.toml` does
depend on `orchestrator-types`. The flat shape exists because the
verifier core has no view of file/line attribution: the provider
reasons over a unified diff and can only point at AC text, not at
source positions.

**Distinct from `validators::ValidatorFinding`.** The validators
crate carries its own `Finding`-shaped type for mechanical-gate
output (`file`, `line`, `severity`, `message`); it has different
fields from this verifier `Finding`, lives in a different bounded
context (`validation.md`), and is emitted by a different binary
family (`ship`, not `ac-verifier-*`). No shared vocabulary beyond
the bare token "finding".
