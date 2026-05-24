# MustDecideHuman

MustDecideHuman captures the exclusive set of critical-problem classes that warrant escalation from autonomous-by-default Captain operation to operator decision. The three classes are doctrine-binding from CLAUDE.md ## HITL discipline.

Distinct from `brief::EscalationMode` — `EscalationMode` describes how the dispatch layer escalates a brief through the topology; `MustDecideHuman` describes which critical-problem class triggered the operator-decision. These are different axes: a brief may escalate autonomously through multiple roles without ever reaching a `MustDecideHuman` condition; conversely, a `MustDecideHuman` event may fire outside any brief dispatch (e.g. a Captain-direct instruction conflict).

## MustDecideHumanKind

The closed set of critical-problem classes that mandate operator escalation. Exactly one of these conditions is the trigger; the Captain determines which applies and routes accordingly. The set is doctrine-binding from CLAUDE.md ## HITL discipline — extending it requires a doctrine PR.

- `IrreversibleSharedStateAction` — an action with durable, shared-scope consequences is imminent and cannot be undone: force-push to a protected branch, deletion of production data, publication of a release tag, destruction of an in-flight brief, or rewriting of public history. The operator decision space is confirm or abort; the Captain MUST NOT proceed unilaterally. Confirmation is required every time, with no standing approval.

- `CaptainGenuinelyStuck` — all available discovery surfaces (cfdb, spec, forge, trace) have been exhausted and the situation cannot be reduced to a brief plus a doctrine reference. The Captain reports the blocker — issue number, doctrine ambiguity, or missing surface — rather than asking "what should I do?". The operator decision space is to supply the missing information, update doctrine, or redirect the task.

- `InstructionConflictsDoctrine` — the received instruction would require the Captain to violate a safety rule or a doctrine constraint. The Captain refuses and escalates, recording the instruction verbatim. The operator decision space is to retract the instruction, update doctrine to accommodate it, or confirm the refusal and close the thread.
