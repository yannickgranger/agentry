# Concept Extraction — Council Worklist

**Status:** transitional. Drains row-by-row as council ratifies dispositions and
code+spec refactors land. Empty file = canonical specs are correct → gate can widen.

**Source:** mechanically extracted from `#### H4` sections across
`specs/concepts/*.md`. No prose authored here.

**Methodology:** see `docs/spec-concept-extraction.md`.

**Heuristic outputs:**
- `owning_crate_hint` — best-guess crate that owns this concept's code.
  Priority: distinctive title token > parent H2's crate > body identifier counts.
- `signal` — which heuristic produced the crate (`title:<tok>` / `parent:<H2>` /
  `body` / `none`).
- `confidence` — `high` / `medium` / `low` / `none`.
- `tags` — `UNGATED_BY_DESIGN` (author explicitly marked it),
  `DOCTRINE_CANDIDATE` (cross-cutting policy, likely `EXTRACT_DOCTRINE_DOC`),
  `TRANSIENT_CANDIDATE` (migration scaffolding, likely `DELETE_TRANSIENT`).

**Disposition vocabulary (council fills):**
- `PROMOTE_TO_H2` — becomes a concept H2 in some `specs/concepts/<name>.md`
- `MERGE_INTO <target>` — fold into another existing concept
- `EXTRACT_DOCTRINE_DOC` — promote to `docs/<topic>.md` cross-cutting policy
- `KEEP_AS_H4_PROSE` — stay as narrative, never gate
- `DELETE_TRANSIENT` — was migration scaffolding, drop

---

## Cluster: `operational invariants` (size 10)

> Council: ratify one disposition for the cluster; it applies to all rows below.

### 1. Operational invariants (not enforced by graph-specs)
- found_in: `profile.md`
- current_parent: `## ProfileFetchError` (parent_crate: `orchestrator-infra`)
- owning_crate_hint: `orchestrator-infra` (signal: `parent:ProfileFetchError`, confidence: `high`)
- ident_hint: `deny_unknown_fields`
- body_opens: _- Profile is checked-in to target_repo. The substrate fetches it via_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 2. Operational invariants (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `high`)
- ident_hint: `InvalidTransition,RoleDone,node_id,is_late_event,NodeId`
- body_opens: _- FSM rejects no events silently. The lifecycle driver translates_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 3. Operational invariants (not enforced by graph-specs)
- found_in: `brief_state_stream.md`
- current_parent: `## RedisStateProjector` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisStateProjector`, confidence: `high`)
- ident_hint: `RedisEventSource,XREAD,None,BriefState,Shipped`
- body_opens: _These are prose-only contracts the production adapters and their_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 4. Operational invariants (not enforced by graph-specs)
- found_in: `brief_workspace.md`
- current_parent: `## GcTarget` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:GcTarget`, confidence: `high`)
- ident_hint: `gc_run`
- body_opens: _> **Note (post-#666 council synthesis §7.2):** filesystem operational_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 5. Operational invariants (not enforced by graph-specs)
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `high`)
- ident_hint: `commit_sha,develop,CommitSha,base_branch,default_work_root_inner`
- body_opens: _- **Cache identity is the resolved 40-character commit SHA, never a branch_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 6. Operational invariants (not enforced by graph-specs)
- found_in: `spawner.md`
- current_parent: `## PodmanSpawner` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:PodmanSpawner`, confidence: `high`)
- ident_hint: `reaper_redis,BudgetExhausted,daemon_resume,cli_abort`
- body_opens: _These are prose-only contracts the spawner substrate must uphold —_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 7. Operational invariants (not enforced by graph-specs)
- found_in: `brief_classification.md`
- current_parent: `## ValidatorPipeline` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:ValidatorPipeline`, confidence: `high`)
- ident_hint: `TaskShape,ValidatorPipeline,BriefKind,requires_behavior_anchor,requires_contract`
- body_opens: _- The captain authors TaskShape; the daemon consumes ValidatorPipeline. The boundary is From<TaskShape>. No code outside the daemon's _
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 8. Operational invariants (not enforced by graph-specs)
- found_in: `brief_contract.md`
- current_parent: `## AssertionId` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:AssertionId`, confidence: `high`)
- ident_hint: `precursor_artifacts`
- body_opens: _- Every Assertion has exactly one anchor._
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 9. Operational invariants (not enforced by graph-specs)
- found_in: `target_repo.md`
- current_parent: `## TargetRepoParseError` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:TargetRepoParseError`, confidence: `high`)
- ident_hint: `TargetRepo,Deserialize,from_str,parse_target_repo,sanitize_target_repo_slug`
- body_opens: _Each invariant is annotated with the brief that lands it. Brief 1a lands_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 10. Operational invariants (not enforced by graph-specs)
- found_in: `tool_pack.md`
- current_parent: `## ToolPack` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:ToolPack`, confidence: `high`)
- ident_hint: `latest`
- body_opens: _- Additive merge. Pack contributions append to the role's existing fields;_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

## Cluster: `context mapping` (size 2)

> Council: ratify one disposition for the cluster; it applies to all rows below.

### 11. Context mapping
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `high`)
- ident_hint: `intake_validation,captain_freshness,anchor_resolver,cache_root,ResolverContext`
- body_opens: _- **published_language** (primary). Materialization publishes a stable_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 12. Context mapping
- found_in: `target_repo.md`
- current_parent: `## TargetRepoParseError` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:TargetRepoParseError`, confidence: `high`)
- ident_hint: `TargetRepo,ForgeId,ForgeConfig`
- body_opens: _TargetRepo is the **Published Language** of the Briefing context._
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 13. A Trigger variant gets its own arm once it gains crew (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## MetaCaptain` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:trigger`, confidence: `high`)
- ident_hint: `RoutineTick,FleetIdle,GateViolation,gate_violation_id,Trigger`
- body_opens: _The combined FleetIdle | RoutineTick | GateViolation empty-crew arm_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 14. Aliases
- found_in: `target_repo.md`
- current_parent: `## TargetRepoParseError` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:TargetRepoParseError`, confidence: `medium`)
- ident_hint: `repo_url,Project,repo_clone_url,clone_url,repo_name`
- body_opens: _The following names appear in the codebase, specs, or operator docs_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 15. Behavior anchor verification
- found_in: `brief_contract.md`
- current_parent: `## AssertionId` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:AssertionId`, confidence: `medium`)
- ident_hint: `base_branch,tool,cargo,test_path,test_name`
- body_opens: _The protocol for verifying an AssertionAnchor::Behavior against_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 16. Brief Composition Boundary (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## MetaCaptain` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `coder-precommit` (signal: `title:brief`, confidence: `high`)
- ident_hint: `Brief,ConnectionManager,async,fn`
- body_opens: _Composing a Brief (id, topology, payload, budget, escalation,_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 17. Brief.contract field
- found_in: `brief_contract.md`
- current_parent: `## AssertionId` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `coder-precommit` (signal: `title:brief`, confidence: `high`)
- body_opens: _Optional field on Brief.Payload. When_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 18. Brief.kind field
- found_in: `brief_classification.md`
- current_parent: `## ValidatorPipeline` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `coder-precommit` (signal: `title:brief`, confidence: `high`)
- ident_hint: `kind,refactor`
- body_opens: _Field name preserved as kind for serde wire-format continuity. The field's *type* changes from Option<BriefKind> (legacy) to Option<Tas_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 19. Context Mapping - brief_lifecycle -> dreaming (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `coder-precommit` (signal: `title:brief`, confidence: `high`)
- ident_hint: `brief_lifecycle,BriefState,BriefEvent,WalkConfig,Verdict`
- body_opens: _Pattern: **published_language**. brief_lifecycle publishes the FSM_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 20. Crew roster lives in the routing table (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## MetaCaptain` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:MetaCaptain`, confidence: `medium`)
- ident_hint: `Trigger,match`
- body_opens: _The set of crew members dispatched for each Trigger variant is the_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 21. Crew-member Lesson attribution (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## DiagnosticCrew` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:lesson`, confidence: `high`)
- ident_hint: `LessonKind,SplitBrain,Lesson,Lessons`
- body_opens: _Every lessons::Lesson a crew member emits MUST be attributable to the_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 22. Cross-references
- found_in: `brief_workspace.md`
- current_parent: `## GcTarget` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:GcTarget`, confidence: `medium`)
- ident_hint: `BriefWorkspace,WorkspaceMount,TerminationDisposition`
- body_opens: _- spawner.md consumes BriefWorkspace as the optional_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 23. Daemon resume on boot
- found_in: `brief_lifecycle.md`
- current_parent: `## ResumeReport` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `title:daemon`, confidence: `high`)
- ident_hint: `orchestratord,BriefStateRecord,KEYS,ResumeReport,kept_alive`
- body_opens: _Every orchestratord boot runs an orphan scan before the wall-clock_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 24. DAG execution semantics (message_graph)
- found_in: `registry.md`
- current_parent: `## MessageEdge` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:MessageEdge`, confidence: `medium`)
- ident_hint: `message_graph,RoutedMessage`
- body_opens: _The team's message_graph defines both message routing AND the execution_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 25. Enforcement
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `medium`)
- ident_hint: `CommitSha`
- body_opens: _- **cfdb ban-rule** arch-ban-hardcoded-cfdb-cache-path.cypher — bans the_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 26. Entry-transition invariant (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `BriefEvent,RoleDone,Submitted,CoderStarted,InvalidTransition`
- body_opens: _The "unknown role is invisible" rule above holds for **non-entry**_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 27. F6 autonomous resolution (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `CoderDisagreed`
- body_opens: _When brief.escalation == EscalationMode::Autonomous and the FSM_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 28. F6 escalation — coder disagreement → captain decide
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-types` (signal: `title:decide`, confidence: `high`)
- ident_hint: `applied_form,rationale,Done,run_data,node_id`
- body_opens: _When the coder's self-review reports all_applied=false but every_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 29. Fence-rule roadmap (out of scope for this PR)
- found_in: `spawner.md`
- current_parent: `## PodmanSpawner` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:PodmanSpawner`, confidence: `medium`)
- ident_hint: `pub,cli_abort,daemon_resume,watchdog`
- body_opens: _These invariants are prose-only today. Follow-up cypher rules to_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 30. Forbidden patterns
- found_in: `secrets.md`
- current_parent: _(file top-level)_ (parent_crate: `?`)
- owning_crate_hint: `?` (signal: `none`, confidence: `none`)
- ident_hint: `passthru_env`
- body_opens: _- Never bind-mount a host user-config file (e.g. ~/.claude/settings.json)_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 31. Forward types (each gets its `##` heading in its implementation PR)
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `medium`)
- ident_hint: `MaterializationConfig,Config,EnsureExtractedRequest,EnsureExtractedOutcome`
- body_opens: _- MaterializationConfig — the [materialization] section added to the_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 32. FSM transition flow (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `WalkConfig,retry,BudgetExhausted,Shipped,Authoring`
- body_opens: _After the collapse the FSM is no longer a fixed phase chain. The_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 33. Intentional non-goals
- found_in: `secrets.md`
- current_parent: _(file top-level)_ (parent_crate: `?`)
- owning_crate_hint: `?` (signal: `none`, confidence: `none`)
- body_opens: _- No Vault, KeePass-as-a-service, Infisical, or any external secret_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 34. Invariants
- found_in: `captain_ground.md`
- current_parent: `## PriorLessonsRow` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:PriorLessonsRow`, confidence: `high`)
- ident_hint: `discovered_at`
- body_opens: _- **Ordering:** matches LessonStore::relevant_for's ordering_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 35. Migration appendix — beta-b collapse (post-#495b)
- found_in: `brief_lifecycle.md`
- current_parent: `## DisagreementSummary` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:DisagreementSummary`, confidence: `medium`)
- ident_hint: `ReworkTarget,BriefState,authoring,verifying,PhaseGates`
- body_opens: _The 11-variant phase-enum FSM was collapsed to 4 variants in_
- tags: `TRANSIENT_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 36. Migration plan
- found_in: `target_repo.md`
- current_parent: `## TargetRepoParseError` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:TargetRepoParseError`, confidence: `medium`)
- ident_hint: `TargetRepo,TargetRepoParseError,parse_target_repo,sanitize_target_repo_slug,target_repo`
- body_opens: _The canonical migration sequence is brief 1a → 1b → 2 → 3. Brief 1a is_
- tags: `TRANSIENT_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 37. Operator abort (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `RedisEventSource,BriefState,BriefStateRecord,AbortRequested,XTRIM`
- body_opens: _orchestrator abort <brief_id> is the canonical surgical-shutdown path._
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 38. Partial-failure isolation (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## DiagnosticCrew` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:DiagnosticCrew`, confidence: `medium`)
- body_opens: _The dispatcher XADDs each crew member's brief independently and does not_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 39. Per-trigger crew dispatch — one brief per member (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## DiagnosticCrew` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:trigger`, confidence: `high`)
- ident_hint: `BriefFailed,Brief,RoutineTick,async,ConnectionManager`
- body_opens: _When a non-BriefFailed trigger gains crew, the dispatcher composes and_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 40. Public items
- found_in: `captain_ground.md`
- current_parent: `## PriorLessonsRow` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:PriorLessonsRow`, confidence: `medium`)
- body_opens: _- pub struct PriorLessonsRow — at minimum fields: id: LessonId,_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 41. Real-infra substrate for Behavior anchor verification
- found_in: `brief_contract.md`
- current_parent: `## AssertionId` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `parent:AssertionId`, confidence: `medium`)
- ident_hint: `AGENTRY_REDIS__URL,passthru_env,rewrite_loopback_redis_url,AGENTRY_TEST_REDIS_URL`
- body_opens: _The protocol's "verifiable against real infra" claim is only honored when_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 42. Retention bounds (not enforced by graph-specs)
- found_in: `brief_state_stream.md`
- current_parent: `## RedisStateProjector` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisStateProjector`, confidence: `high`)
- ident_hint: `cleanup_failed_brief,cleanup_shipped_no_op_brief`
- body_opens: _Submit-time MAXLEN: agentry:briefs is trimmed to ~10000 entries via_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 43. Role-name → kind mapping (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-types` (signal: `title:rolename`, confidence: `high`)
- ident_hint: `role_by_agent,Done,coder,CoderStarted,RoleDone`
- body_opens: _The spawner emits the full role name on each agent's spawn event_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 44. Substrate-auth probe (behavior extension)
- found_in: `intake_validation.md`
- current_parent: `## IntakeError` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `title:auth_probe`, confidence: `high`)
- ident_hint: `claude,brf_work_674_failed_verdict_emission,Failed,BriefRejected,BriefStateRecord`
- body_opens: _Every brief intake runs a substrate-auth probe BEFORE contract-anchor_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 45. TaskShape-to-pipeline mapping
- found_in: `brief_classification.md`
- current_parent: `## ValidatorPipeline` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:taskshape`, confidence: `high`)
- ident_hint: `TaskShape`
- body_opens: _The boundary translation. Implemented as impl From<TaskShape> for ValidatorPipeline in crates/orchestrator-types/src/pipeline.rs. Lives _
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 46. Trigger ingress and reason-gating (not enforced by graph-specs)
- found_in: `dreaming.md`
- current_parent: `## Trigger` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `orchestrator-types` (signal: `title:trigger`, confidence: `high`)
- ident_hint: `Trigger,dream_listener,Verdict,brief_failed,failed_brief_id`
- body_opens: _The four Trigger variants are one closed set with **one** ingress:_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 47. Trust boundaries
- found_in: `secrets.md`
- current_parent: _(file top-level)_ (parent_crate: `?`)
- owning_crate_hint: `orchestrator-runtime` (signal: `body`, confidence: `low`)
- ident_hint: `load_signing_key,GITEA_TOKEN,passthru_env`
- body_opens: _Secrets cross three surfaces, and each surface enforces a different_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 48. Ubiquitous language
- found_in: `repo_materialization.md`
- current_parent: `## MaterializeOutcome` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:MaterializeOutcome`, confidence: `medium`)
- ident_hint: `commit_sha,resolved_sha,head_sha,cache_root,work_root`
- body_opens: _- Canonical term: **materialization** (the act) / **materialized snapshot**_
- tags: `DOCTRINE_CANDIDATE`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 49. Validator-dispatch kind (legacy)
- found_in: `briefing.md`
- current_parent: `## BriefId` (parent_crate: `orchestrator-types`)
- owning_crate_hint: `validators` (signal: `title:validator`, confidence: `high`)
- ident_hint: `BriefKind,TaskShape,ValidatorPipeline,Brief`
- body_opens: _> **Superseded by specs/concepts/brief_classification.md.** The single_
- tags: _none_
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

### 50. Wall-clock reaper transition (not enforced by graph-specs)
- found_in: `brief_lifecycle.md`
- current_parent: `## RedisReaperSink` (parent_crate: `orchestrator-runtime`)
- owning_crate_hint: `orchestrator-runtime` (signal: `parent:RedisReaperSink`, confidence: `medium`)
- ident_hint: `Done,BriefState,Shipped,Failed,BriefEvent`
- body_opens: _The daemon's wall-clock reaper closes the orphan-without-Failed class_
- tags: `UNGATED_BY_DESIGN`
- proposed_owner_context: _<COUNCIL>_
- proposed_disposition: _<COUNCIL>_
- code_refactor: _<COUNCIL>_

---

## Summary

- 50 H4 rows total
- 40 distinct dup_class clusters
- 2 clusters with size > 1

**Confidence distribution:**
- high: 28
- medium: 19
- low: 1
- none: 2

**Owning-crate distribution (post-refinement):**
- `orchestrator-runtime`: 22
- `orchestrator-types`: 20
- `coder-precommit`: 4
- `?`: 2
- `orchestrator-infra`: 1
- `validators`: 1

**Tag distribution:**
- `UNGATED_BY_DESIGN`: 26
- `DOCTRINE_CANDIDATE`: 8
- `TRANSIENT_CANDIDATE`: 2
