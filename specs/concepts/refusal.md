# Refusal

> Status: **ratified**. Code landing PR: #247. The `stream_claude` consumer
> in `agentry-role-runtime` now parses each transcript line with the
> JSON-strict `parse_tool_refusal` helper and emits a typed
> `tool_refused` event via `emit_tool_refused` whenever the line carries
> a `"type":"tool_use_denied"` or `"permission_denied":true` shape. The
> `EventKind::ToolRefused` variant from #233a is the producer-side wire
> form (lifted from `claude --allowedTools` fences); the daemon-side
> permit-broker producer remains future work.

The bounded context that owns *observation of refused tool invocations*.
When Claude's `--allowedTools` fence rejects a tool call, or when the
daemon's permit broker post-hoc audit kills a `tool_call` event for being
outside the role's `ToolAllowlist`, the substrate emits a
`tool_refused` event onto the agent's NDJSON stdout / brief trace stream.
Refusal events let the dashboard, captain, and future officer-council
roles distinguish *the agent tried and was stopped* from *the agent
chose not to act*.

The wire shape lives on `EventKind::ToolRefused { tool, command }` (see
the agent contract): `tool` is the symbolic name of the rejected tool,
`command` is the concrete invocation string when one was available
(e.g. the Bash command line). `command` is `None` for refusals at the
tool-name level (the role is not allowed to call `Read` at all).

Refusal is **not** a verdict. A refused tool is a single event mid-run;
the role keeps running unless it chooses to escalate. The daemon does
not promote a `tool_refused` to a terminal `done failed` automatically —
that policy belongs to the role's prompt and the permit broker's kill
threshold, not to the wire format.

#### Operational invariants

- INV-refusal-typed-parse-only: **Refusal events are emitted ONLY via the JSON-strict `parse_tool_refusal` helper + `emit_tool_refused`; no free-form refusal text reaches the trace stream.** Per H1: `stream_claude` parses each transcript line via `parse_tool_refusal` and only emits `tool_refused` when the JSON-strict shape matches `"type":"tool_use_denied"` or `"permission_denied":true`.
  [enforced-by: prose-only — single parse-and-emit site in `crates/agentry-role-runtime/src/claude.rs` (stream_claude consumer); behavioural coverage in refusal parse tests; retire-when: arch-ban-tool-refused-emit-outside-stream-claude — when a cypher rule can detect a `tool_refused` event emission outside the canonical helper, promote]

- INV-refusal-emit-on-claude-or-permit-broker: **`tool_refused` events have exactly two producers: Claude's `--allowedTools` fence (refusal at the model-process boundary) and the daemon's permit broker (post-hoc kill of a `tool_call` event outside the role's `ToolAllowlist`).** Per H1: refusal events let downstream consumers distinguish 'the agent tried and was stopped' from 'the agent chose not to act'. The daemon-side permit-broker producer is future work; the Claude side is canonical today.
  [enforced-by: prose-only — `stream_claude` parses Claude refusal output; daemon permit-broker future-work tracking; retire-when: never — the two-producer boundary is doctrine]
