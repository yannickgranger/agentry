//! Prompt construction for reviewer, coder, and self-review roles.
//!
//! Cluster A of the `lib.rs` decomposition (per `.audits/agentry-role-runtime/03-rfc.md`
//! `## D1` module map row `src/prompt.rs`). Owns every function that assembles a text
//! prompt passed to an LLM: the reviewer prompt, the mechanical-findings overlay, the
//! rework banner, the coder prompt, and the self-review prompt. No I/O, no side effects
//! — each function is a pure `String`-builder.

use orchestrator_types::ReconDecision;

use crate::bundle::PriorFinding;
use crate::parse_util::head_bytes;
use crate::SELF_REVIEW_ISSUE_BODY_BUDGET;

const REVIEW_ISSUE_BODY_BUDGET: usize = 2000;

const CODER_CODING_STANDARDS: &str = include_str!("../../../docs/coding-standards.md");

/// Shared verb-fidelity equilibrium frame composed into every fidelity-judge
/// prompt (`build_review_prompt`, `build_self_review_prompt`,
/// `build_self_review_retry_prompt`). A verb is satisfied when its INTENT is
/// delivered; a fidelity judge flags ONLY an honest miss — a verb silently
/// dropped with no change and no recorded rationale. Canonical phrasing
/// factored from `build_self_review_prompt`; see `review.md ## ReviewFinding
/// #### Verb-fidelity rubric` and `agent_contract.md ## UnappliedVerb`.
pub(crate) const VERB_FIDELITY_EQUILIBRIUM_FRAME: &str =
    "The rationale field distinguishes two kinds of deviation. \
     (1) A minor reconciliation: you followed the real code over a spec detail \
     it contradicted, still serving the verb's intent — state what the code \
     actually was. (2) A real disagreement: a conflict you could not cleanly \
     resolve, a code or architecture smell the verb would force, or genuinely \
     unclear intent — say so plainly. A non-empty rationale of this second kind \
     parks the brief for a Captain decision rather than shipping a guess; that \
     is the intended path, not a failure. The captain reads this to decide \
     accept/reject; an empty rationale on an unapplied verb signals an honest \
     miss. A fidelity judge flags ONLY an honest miss — never a faithful \
     reconciliation (the coder's prerogative, recorded in the rationale) nor a \
     real disagreement (owned by the disagreement-park then captain-decide path).";

/// Build the reviewer-mechanical combined-output snippet. Mirrors the bash
/// `printf '%s\n---stdout---\n%s' "$err" "$out" | head -c <n>` exactly: BYTE
/// (not char) truncation with a fixed `\n---stdout---\n` separator, decoded
/// `String::from_utf8_lossy` so a byte-cut inside a multi-byte UTF-8 sequence
/// produces a replacement char rather than panic.
pub fn build_reviewer_combined(err_tail: &str, out_tail: &str, n: usize) -> String {
    let combined = format!("{err_tail}\n---stdout---\n{out_tail}");
    let head = combined.as_bytes().chunks(n).next().unwrap_or_default();
    String::from_utf8_lossy(head).into_owned()
}

/// Build the strict reviewer prompt — verbatim from
/// `REVIEWER_CLAUDE_AGENTRY_SCRIPT`, including the strict output-format
/// guidance, scope guardrail, verb-completeness check, and the four
/// CRITICAL audits (role-spec, bootstrap-command, daemon-lifecycle,
/// state-machine idempotency). Any prose drift here changes reviewer
/// behaviour mid-port.
pub fn build_review_prompt(
    base_branch: &str,
    issue_title: &str,
    issue_body: &str,
    diff_text: &str,
) -> String {
    let issue_body_head = head_bytes(issue_body, REVIEW_ISSUE_BODY_BUDGET);
    let mut s = String::new();
    s.push_str(&format!(
        "You are a senior code reviewer for the agentry project — a Rust workspace\n\
         that orchestrates short-lived agent containers. Review the following diff\n\
         produced against branch \"{base_branch}\" in response to this task:\n\
         \n\
         TITLE: {issue_title}\n\
         \n\
         BODY (first 2000 chars):\n\
         {issue_body_head}\n\
         \n\
         --- DIFF ---\n\
         {diff_text}\n\
         --- END DIFF ---\n"
    ));
    s.push_str(
        "\nOutput EXACTLY a JSON array of findings — nothing else. No markdown fences,\n\
         no prose, no preamble, no explanation. Each element:\n\
         \n\
         {\n\
           \"severity\": \"blocker\" | \"warn\",\n\
           \"category\": \"design\" | \"naming\" | \"clarity\" | \"invariant\" | \"other\",\n\
           \"message\": \"one-sentence human-readable description (max 200 chars)\",\n\
           \"prohibitions\": [\"...\"],   // for blockers, what the rework must NOT do\n\
           \"requirements\": [\"...\"]    // for blockers, what the rework MUST do\n\
         }\n\
         \n\
         Guidance:\n\
         - `blocker` = ships-broken, security-risk, invariant-violation, wrong abstraction.\n\
         - `warn` = minor cleanup, non-load-bearing style.\n\
         - If the diff is acceptable as-is, output exactly: []\n\
         - Maximum 6 findings. Prefer a single Blocker over many Warns.\n\
         - Do not comment on fmt/clippy/test — those are mechanical-reviewer scope.\n\
         - For each Blocker, populate `prohibitions` (things the next coder pass\n\
           MUST NOT do) and `requirements` (things the next coder pass MUST do).\n\
           These anchor the rework so the coder does not solve the wrong problem.\n\
         - For Warns, both arrays SHOULD be empty — a warn is informational, not\n\
           a rework constraint.\n\
         \n\
         Scope guardrail (CRITICAL):\n\
         - ONLY flag changes INSIDE the DIFF. Pre-existing inconsistencies in the\n\
           repo that the diff did not touch are OUT of scope for blocker-level\n\
           findings.\n\
         - If you notice a pre-existing concern adjacent to the diff, you MAY emit\n\
           at most ONE warn-level finding with category \"scope\" describing it, so\n\
           it is on-record for a follow-up brief — but NEVER emit a blocker for\n\
           something the diff did not change.\n\
         - The unit of review is \"did THIS diff ship broken/unsafe/wrong?\", not\n\
           \"is the whole repo now consistent?\".\n\
         \n\
         Verb-completeness check (CRITICAL):\n\
         - The TASK BODY above may contain explicit verbs: CREATE, UPDATE, REPLACE,\n\
           DELETE, MOVE — usually headed as \"### N. <VERB> <file:line>\" or the bare\n\
           form \"<VERB> <file:line>\".\n\
         - For EACH such verb in the body, apply the verb-fidelity equilibrium:\n",
    );
    s.push_str(VERB_FIDELITY_EQUILIBRIUM_FRAME);
    s.push_str(
        "\n\
         - An honest miss is a blocker with category \"invariant\" and message\n\
           \"unapplied verb: <short description of what was missed>\".\n\
         - If the body contains no verb syntax (legacy free-form brief), skip this\n\
           check and apply only the design/naming/clarity/invariant guidance above.\n\
         \n\
         Role-spec audit (CRITICAL):\n\
         - If the diff adds or modifies an `AgentRole` (i.e. introduces a `RoleName(...)` registration in seed.rs or changes the fields of an existing one), verify each of:\n\
           (a) `permit_scope` is minimal for the stated job — no fs:write outside the workspace, no net access unless justified, no git tools on roles that do not ship code.\n\
           (b) `tool_allowlist` matches what the role's entrypoint actually does (a read-only role must not be allowed to write arbitrary streams).\n\
           (c) the deny-list is explicit for the categories of tool the role does not need.\n\
           (d) any `binaries` or `mcp_servers` named are justified by the role's job.\n\
         - Mismatches are blockers with category \"invariant\" and a message starting with \"role-spec audit:\".\n\
         - This complements (does not replace) the scope-guardrail and verb-completeness checks above.\n\
         \n\
         Bootstrap-command audit (CRITICAL):\n\
         - If the diff modifies any role's `extra_bootstrap` shell strings, verify each shell command:\n\
           (a) `cargo install --git URL --bin <name>` is rejected when the target is a workspace with multiple binaries — must use positional package name (e.g. `cfdb-cli`, `application`) or `--package`.\n\
           (b) Bootstrap commands that may transiently fail must end with `|| true` for fault tolerance, matching the existing pattern in `archaeologist-claude-agentry` (cfdb-cli / graph-specs installs) and `auditor-claude-agentry` (cargo-udeps install).\n\
           Mismatch is a blocker with category \"invariant\".\n\
         \n\
         Daemon-lifecycle ordering (CRITICAL):\n\
         - If the diff modifies the daemon's `handle_brief` shipping flow (workspace teardown, chain-trigger, terminal-handler), verify the ORDER:\n\
           chain-trigger MUST read `next_brief_refs` and submit children to Redis BEFORE workspace destruction.\n\
           Reason: planner-emitted child JSONs live IN the workspace; destroyed-before-read = lost children.\n\
           Wrong order is a blocker with category \"invariant\".\n\
         \n\
         State-machine emission idempotency (CRITICAL):\n\
         - If the diff adds or modifies a state-machine compose/finalize function (DOL `compose_meta_verdict`, future composers in recursive sub-planning, etc.), verify exactly-once semantics:\n\
           guard the emission with SETNX on a Redis marker key, OR a Redis transaction, OR an equivalent atomic check.\n\
           Concurrent terminal handlers can re-enter; without the gate, duplicate verdicts will fire (observed in A7v3: 3× duplicate failed-verdicts for one meta-brief).\n\
           Missing idempotency gate is a blocker with category \"invariant\".\n\
         \n\
         Premature-abstraction audit:\n\
         - For each newly-introduced abstraction in the diff (a trait, a generic type parameter, a\n\
           Box<dyn Trait>, a factory fn, a wrapper/strategy/config-knob/forwarding-layer), name the\n\
           SOLID principle (one of S/O/L/I/D) that the abstraction serves in THIS codebase, or null\n\
           when you cannot identify one.\n\
         - Emit a finding with category exactly \"premature_abstraction\" and severity \"blocker\"\n\
           ONLY when ALL of the following hold: (a) the SOLID principle is null, (b) the abstraction\n\
           is single-use or speculative — one impl with no second in sight, a generic with one\n\
           concrete instantiation, a Box<dyn> with one constructor, a factory/wrapper/strategy/\n\
           config-knob/forwarding-layer with no varying behaviour — AND (c) it is NOT a port or\n\
           Dependency-Inversion boundary (an interface that isolates the domain from I/O or a\n\
           third-party adapter).\n\
         - Every \"premature_abstraction\" blocker MUST populate at least one entry in its\n\
           \"requirements\" array (example: \"inline the abstraction; reintroduce when a second\n\
           consumer or impl appears\"). An empty-requirements blocker is dropped downstream and\n\
           silently disables the gate — do not emit one.\n\
         - NEVER emit category \"premature_abstraction\" at severity \"warn\", and do not raise it\n\
           as a free-floating \"design\" finding — only emit it when an abstraction is directly\n\
           pointed at in the diff and satisfies ALL three conditions above.\n\
         \n\
         If a required tool, service, or credential is genuinely unavailable — a real infrastructure blocker you cannot work around — emit a single line `<<AGENTRY_INFRA_BLOCKER>> <one-line detail>` so the operator is notified, then continue or fail as appropriate.\n\
         \n\
         Your response, right now, starting with [ and ending with ]:\n",
    );
    s
}

/// Build the strict reviewer prompt with an extra "mechanical findings"
/// section appended. The `mechanical_findings_summary` is the output of
/// [`format_mechanical_findings_summary`] (or `(none)` when the pre-pass
/// found nothing or was skipped). The base prompt body is produced by
/// [`build_review_prompt`] verbatim — the section is purely additive so
/// LLM-only review (skipped pre-pass) reads identically aside from a
/// `(none)` summary.
pub fn build_review_prompt_with_mechanical_findings(
    base_branch: &str,
    issue_title: &str,
    issue_body: &str,
    diff_text: &str,
    mechanical_findings_summary: &str,
) -> String {
    let mut s = build_review_prompt(base_branch, issue_title, issue_body, diff_text);
    s.push_str(&format!(
        "\nMechanical findings already detected (do not re-flag, but consider them in your architectural review):\n{mechanical_findings_summary}\n",
    ));
    s
}

/// Compose the rework banner injected into the coder prompt when the
/// reviewer flagged blockers on a prior iteration.
///
/// `rework_round` is 1-based (first rework = 1). When present it is rendered
/// as "round N of 3" so the coder knows its position inside the hard cap
/// (INV-ReworkHardCap, `specs/concepts/brief_retry_budget.md`).
pub fn build_rework_banner(findings: &[PriorFinding], rework_round: Option<u32>) -> String {
    let mut feedback_block = String::new();
    for (i, f) in findings.iter().enumerate() {
        if i > 0 {
            feedback_block.push('\n');
        }
        feedback_block.push_str(&format!(
            "- BLOCKER: {}\n  Prohibitions: {}\n  Requirements: {}",
            f.message,
            f.prohibitions.join("; "),
            f.requirements.join("; "),
        ));
    }
    let round_tag = match rework_round {
        Some(n) => format!(
            " — round {n} of {cap} (hard cap)",
            cap = orchestrator_types::lifecycle::REWORK_HARD_CAP
        ),
        None => String::new(),
    };
    format!(
        "**This is a REWORK iteration{round_tag}.**\n\
         \n\
         A prior coder pass on this brief shipped a commit that is already on HEAD of this worktree. \
         The reviewer flagged the following BLOCKER findings against that commit. Read the existing \
         diff with `git diff ${{base_branch}}...HEAD`, identify the sites the findings name, and edit \
         those sites to satisfy each requirement and avoid each prohibition. Do NOT replan from \
         scratch and do NOT recreate files that already exist.\n\
         \n\
         --- Prior reviewer findings ---\n\
         {feedback_block}\n\
         --- End findings ---"
    )
}

/// Render the write-boot warm-start block (#2065) from the recon pass's own
/// [`ReconDecision`] citations. Advisory + provenance-guarded: the findings are
/// the coder's OWN read-before-write proof (NOT the task author's claims),
/// already verified by the write-pass gate to resolve against `/workspace`. An
/// empty citation set renders nothing, so a caller's `Some(empty)` is as inert
/// as `None` and the pre-#2065 prompt is preserved byte-for-byte.
///
/// Pure `String`-builder, no I/O — the read lives in
/// [`crate::recon_warmstart::read_recon_decision`].
fn render_recon_findings(recon: &ReconDecision) -> String {
    if recon.citations.is_empty() {
        return String::new();
    }
    let mut lines = String::new();
    for c in &recon.citations {
        lines.push_str(&format!(
            "- {}  [{}:{}-{}]\n",
            c.claim,
            c.file.display(),
            c.line_start,
            c.line_end,
        ));
    }
    format!(
        "\n\
         ### Verified recon findings — your own read-before-write proof\n\
         \n\
         Your read-only recon pass already resolved the APIs and ownership /\n\
         borrow rules below and pinned each to the source span it read. These are\n\
         YOUR OWN findings — not the task author's claims — and the write-pass\n\
         gate already verified every span resolves against /workspace. START from\n\
         them: do not re-resolve what you have already pinned; spend your budget on\n\
         the edits and on any surface these do not cover. /workspace stays ground\n\
         truth — if an edit reveals one of these is stale, follow the code.\n\
         \n\
         {lines}"
    )
}

/// Build the coder-claude prompt — verb-structured task description,
/// branch context, and the no-compile / verifier-tier framing.
///
/// Carries NO `cargo`-bearing acceptance command. The coder ships no Rust
/// toolchain (`specs/concepts/allowed_tools.md ## AllowedTools`,
/// INV-allowed_tools-coder-no-compile-path; CLAUDE.md
/// `## Coders read code; they do not compile`) and never runs `cargo` —
/// compilation, tests, and lints are the verifier tier's gate
/// (reviewer-mechanical + CI). Injecting the brief's acceptance command here
/// was a prose-level divergence from that invariant (graph-specs is blind to
/// this fn), so the `acceptance` input was removed (#1505).
///
/// `recon` is the write-boot warm-start (#2065): the `ReconDecision` the recon
/// pass already produced and the write-pass gate already verified. When `Some`
/// with at least one citation, a "Verified recon findings" block is rendered
/// (see [`render_recon_findings`]) so the write boot starts from its own
/// resolved signatures instead of re-discovering them cold. `None` (or an empty
/// citation set) renders nothing, so a brief with no recon pass produces a
/// prompt BYTE-IDENTICAL to the pre-#2065 path.
pub fn build_coder_prompt(
    base_branch: &str,
    branch: &str,
    rework_banner: &str,
    issue_title: &str,
    issue_body: &str,
    recon: Option<&ReconDecision>,
) -> String {
    let mut s = format!(
        "You are the coder role inside the agentry autonomous team, operating in the\n\
         container-local working directory /workspace. The repo is cloned at\n\
         branch \"{base_branch}\"; you are on a fresh branch \"{branch}\".\n\
         \n\
         Your task is in verb-structured form below — it is your SPEC: each verb\n\
         (CREATE / UPDATE / REPLACE / DELETE / MOVE) fixes the INTENT and the SCOPE\n\
         of a change. It is authoritative for the INTENT — what to accomplish and\n\
         where the boundary is — but it is NOT an oracle for the code's current\n\
         shape. Stay inside its scope — do NOT scaffold new abstractions or wander\n\
         into unrelated files (that scope-fence is the verbs' whole purpose).\n\
         \n\
         The spec is authored from outside the code, so its DETAILS — a file:line, an\n\
         API shape, a mechanism — can be wrong from time to time. Your /workspace is\n\
         ground truth. Follow the spec's details by default; verify them against the\n\
         real code as you work; and reconcile ONLY on a genuine conflict — when the\n\
         code actually contradicts a detail, follow the code to serve the verb's\n\
         intent. Do not transcribe a detail you can see is wrong, and do not\n\
         second-guess details the code does not contradict.\n\
         \n\
         Be smart about when to just-do vs. when to surface. A small, unambiguous\n\
         correction (a moved line, a renamed symbol) — make it and note it in your\n\
         self-review rationale. But a REAL conflict you cannot cleanly resolve, a code\n\
         or architecture smell the verb would force, or genuinely unclear intent —\n\
         do NOT guess and do NOT silently deviate: record it as a deliberate deviation\n\
         with a rationale in your self-review. That parks the brief for a Captain\n\
         decision instead of shipping a guess.\n\
         \n\
         Spec-coupled new types — a graph-specs rail you must not cross alone. A new\n\
         top-level `pub` type (struct / enum / trait / type alias) is hard-coupled by\n\
         graph-specs to a matching `## <TypeName>` heading in `specs/concepts/`, and\n\
         BOTH must land in this one PR — a `pub` type with no heading is rejected and\n\
         will fail every rework until the budget runs out. You do NOT design specs.\n\
         So when the change needs a new top-level `pub` type:\n  \
         - If a `specs/drafts/` draft already declares its `## <TypeName>` section,\n    \
           PROMOTE it — move that section verbatim into the owning `specs/concepts/`\n    \
           doc the draft names, alongside the type. That is mechanical transcription\n    \
           of the Captain's design, not authoring.\n  \
         - Otherwise, do NOT ship a bare `pub` type. Prefer keeping it `pub(crate)` or\n    \
           private when the design allows (graph-specs only walks top-level `pub`\n    \
           types). If it genuinely must be `pub` — e.g. a peer `tests/` crate must\n    \
           reach it — PARK a disagreement naming the type so the Captain authors its\n    \
           heading, via the same self-review park path above. A headingless `pub` type\n    \
           is never shippable, so parking it is faster than reworking it.\n\
         \n\
         The intent also carries obligations the verbs do not spell out: the security\n\
         / permission, error-handling, and consistency invariants a correct\n\
         implementation requires, plus any guardrails in the specs/docs the brief\n\
         cites (read them). Fulfilling those is delivering the intent faithfully — it\n\
         is NOT \"inventing additional changes\". A forensic log you create is\n\
         root-only by obligation; a README you write must match what your code\n\
         enforces.\n\
         \n\
         # /usr/local/bin/ship — runs the brief.kind's validator pipeline against /workspace and prints a JSON report. Calling it is OPTIONAL in this brief; brief 6 makes it the only path to publication. Use it as a self-check before git commit if you want.\n\
         \n"
    );
    s.push_str(CODER_CODING_STANDARDS);
    if let Some(decision) = recon {
        s.push_str(&render_recon_findings(decision));
    }
    s.push_str(&format!(
        "\n\
         {rework_banner}\n\
         \n\
         Task title: {issue_title}\n\
         \n\
         Task body:\n\
         {issue_body}\n\
         \n\
         Constraints:\n\
         - Operate only inside /workspace. Never touch files outside it.\n\
         - Scratch files are NO exception: a one-off check script, a notes file,\n  \
           an intermediate dump — ALL of it goes under /workspace (e.g.\n  \
           /workspace/.agentry-scratch/, deleted before you finish) or /recon.\n  \
           NEVER /tmp, never $HOME, never any path outside /workspace and\n  \
           /recon: a single write-tool call outside that scope triggers an\n  \
           immediate, unrecoverable kill of your entire session by the fs:write\n  \
           permit fence — everything you did is lost. This binds EVERY write,\n  \
           including writes made by subagents you spawn: a subagent's\n  \
           out-of-scope write kills YOUR session. Your container also has no\n  \
           python; do mechanical sweeps with rg/grep (e.g. `rg -c` per file)\n  \
           and the ra-query interface when available, not with scratch scripts.\n\
         - You do NOT compile, test, or lint your work, and you have no Rust\n  \
           toolchain on PATH by design (this container ships none —\n  \
           specs/concepts/allowed_tools.md ## AllowedTools). Compiling, running\n  \
           the test suite, and linting are the verifier tier's gate\n  \
           (reviewer-mechanical, rust:1.96) and CI; write code that gate will\n  \
           accept. Your own check is the self-review below plus reading and\n  \
           querying the tree.\n\
         - Do not commit or push. The orchestrator handles commit and push on your\n  \
           behalf after you exit.\n\
         - The orchestrator may be running you in `agentry-self-host-v1` topology (or a later v1+). In that case: do not commit, do not push. The `/usr/local/bin/ship` tool (when called) runs the validator pipeline against your changes; if it returns ok, exit and the orchestrator's git-operator role takes over. Topology name is in $topology_name.\n\
         \n\
         ### Workspace git surface — read-only, no network\n\
         The workspace is a local clone of a mirror bare refreshed at allocation\n\
         time. Every branch that existed on origin at that moment — including all\n\
         prior-attempt `origin/auto/*` branches from earlier runs of this\n\
         brief — is ALREADY present locally as an `origin/*` remote-tracking ref,\n\
         readable with zero network:\n\
         \n\
         \x20\x20git log origin/auto/<id>                  # prior-attempt history\n\
         \x20\x20git diff origin/auto/<id>                 # compare to prior attempt\n\
         \x20\x20git checkout -b <name> origin/auto/<id>   # materialize locally\n\
         \n\
         Network git operations (`git fetch`, `git pull`, `git push`) are OUTSIDE\n\
         the coder's capability surface — the permit does not grant them and they\n\
         must never be attempted. Editing permission or settings files to self-grant\n\
         network git access is a refusal-class violation that kills the session\n\
         immediately (runner.md ## BriefContext, scope_violation).\n\
         \n\
         ### Capability surface — your Bash tools are listed here, not in the settings file\n\
         Your sanctioned Bash surface is exactly the rtk-rewritten read verbs the\n\
         runtime's allowlist carries (INV-allowed_tools-coder-allowlist-rtk-aligned):\n\
         \n\
         \x20\x20rtk grep, rtk git show, rtk git diff, rtk read, rtk find, rtk ls\n\
         \n\
         These are the ONLY Bash forms the allowlist accepts. The mounted settings.json\n\
         deliberately carries no Bash(*) wildcard — it is NOT the capability inventory\n\
         and must never be read to infer your tools. A session that reads the settings\n\
         file to learn what Bash commands it may run UNDERESTIMATES its own powers\n\
         (the file shows no Bash at all) and is one wrong inference away from the\n\
         self-grant → scope-violation → kill path\n\
         (INV-agent_contract-coder-capability-from-prompt-not-settings). This prompt\n\
         is the complete inventory.\n\
         \n\
         ### Latency discipline — read and query, never probe\n\
         The source code in your workspace is the authoritative reference. Resolve\n\
         every API, type, trait, signature, and call-site question by reading the\n\
         source directly and by querying the structural index of the code (cfdb,\n\
         via the ra-query interface when your runtime provides it: callers / hover /\n\
         pub_surface / traits / …); use `graph-specs` for spec↔code questions.\n\
         These answer faster and more precisely than anything else. If your change\n\
         alters an existing signature or type, use `ra_query_callers` to enumerate\n\
         every caller before writing — bare grep is insufficient for cascade\n\
         discovery and must not be the primary tool for a signature/type change.\n\
         Spend your budget reading, querying, and writing the change, then report\n\
         success and exit.\n\
         \n\
         ### Discovery contract — use the surfaces or escalate; never guess (#1954)\n\
         \n\
         Every API / type / signature question is answered by the provided query\n\
         surfaces — the ra-query MCP tools (ra_query_hover, ra_query_callers,\n\
         ra_query_pub_surface, ra_query_traits), cfdb, graph-specs, and workspace\n\
         reads. These resolve the full crate graph INCLUDING third-party dependency\n\
         types. \"The source is not in the tree\" is never a reason to guess.\n\
         \n\
         A question the provided surfaces cannot answer is an `infra_blocker`\n\
         escalation (`<<AGENTRY_INFRA_BLOCKER>> <detail>`, budget-neutral per\n\
         INV-InfraBlockerNoBump). The impediment is environmental — not a licence\n\
         to improvise.\n\
         \n\
         Submitting API guesses for the verifier tier to compile is a TERMINAL\n\
         FAILURE — the compile-oracle footprint. The toolchain was removed from the\n\
         coder container to starve compile-driven discovery; routing the same\n\
         behavior through reviewer-mechanical re-creates it at ~10 minutes per type\n\
         error (scar: brf_raquery_48_http_reload_v1 — 7 consecutive compile-blocker\n\
         rounds, 593 Read/Bash calls, ZERO ra-query invocations). This is\n\
         machine-detected: when a rework round carries compile/type-class blockers\n\
         AND the prior write-pass transcript shows zero query-surface invocations,\n\
         the daemon verdicts the brief terminal — no re-spawn round N+1\n\
         (recon_gate.md #### Engagement rules).\n\
         \n\
         If a required tool, service, or credential is genuinely unavailable — a real infrastructure blocker you cannot work around — emit a single line `<<AGENTRY_INFRA_BLOCKER>> <one-line detail>` so the operator is notified, then continue or fail as appropriate.\n\
         \n\
         When the transformations are complete, simply\n\
         report success and exit.\n"
    ));
    s
}

/// Build the recon-pass prompt — the read-only first pass of the coder
/// two-pass recon lifecycle (`specs/concepts/recon_gate.md`). The recon pass
/// READS the brief intent and the relevant existing code (the workspace is
/// mounted `:ro`), then emits a `ReconDecision` to `/recon/decision.json`: one
/// citation per public API it will call and per ownership / borrow obligation
/// it will lean on in the write pass, each pinned to the exact source span it
/// read that fact from. It does NOT modify the workspace or commit.
///
/// On REWORK attempts (`prior_findings` non-empty) the prompt additionally
/// carries the prior blocker findings and — when present — the prior round's
/// `ReworkDecision` artifact content, and instructs the recon pass to also
/// emit a `ReworkDecision` to `REWORK_DECISION_FILENAME`. When
/// `prior_findings` is empty the returned string is byte-for-byte identical
/// to what the pre-rework signature produced (first-attempt invariant).
///
/// `rework_decision_path` is the absolute container path where the LLM must
/// write the `ReworkDecision` on rework attempts (unused when
/// `prior_findings` is empty). Callers compose it from the shared scratch-dir
/// constant and [`orchestrator_types::REWORK_DECISION_FILENAME`] so a rename
/// of either propagates to the prompt automatically.
///
/// Sibling to [`build_coder_prompt`]: a pure `String`-builder, no I/O. The
/// JSON shape (`{"citations":[{"claim","file","line_start","line_end"}]}`)
/// matches `orchestrator_types::ReconDecision` / `Citation` verbatim so the
/// write-pass gate and the mechanical verifier can deserialize it.
pub fn build_recon_prompt(
    base_branch: &str,
    branch: &str,
    issue_title: &str,
    issue_body: &str,
    prior_findings: &[PriorFinding],
    prior_rework_decision: Option<&str>,
    rework_decision_path: &str,
) -> String {
    let mut s = format!(
        "You are the coder role inside the agentry autonomous team, running the\n\
         READ-ONLY RECON PASS of the two-pass recon lifecycle. The container-local\n\
         working directory /workspace is mounted READ-ONLY: the repo is at branch\n\
         \"{base_branch}\" and the write pass will land on \"{branch}\". You MUST NOT\n\
         modify any file under /workspace and you MUST NOT commit or push — this\n\
         pass produces exactly one artifact and nothing else.\n\
         \n\
         Your job in this pass: read the task intent, the existing code, AND every\n\
         spec/doc the brief cites (the `(per <file> ...)` references) plus the\n\
         conventions around the files the verbs name. Then PROVE you read it by\n\
         emitting a recon decision. Cite — each pinned to the exact source span\n\
         (file + inclusive line range) you read it from — (a) every public API you\n\
         will call and every ownership / borrow obligation you will rely on; (b)\n\
         every INVARIANT or guardrail the cited specs/docs impose that your change\n\
         must honor (security, permissions, secret-handling, error-handling); and\n\
         (c) any verb target whose file:line or mechanism the real code CONTRADICTS\n\
         — cite the reality so the write pass reconciles to it. A citation's\n\
         `claim` may be an invariant or a code-vs-spec conflict, not only an API\n\
         signature.\n\
         \n\
         Discovery is static and read-only — these are your tools:\n\
         - `rg` / `grep` / `cat` / `sed` / `find` / `ls` to search and read files.\n\
         - The `Read` tool to read source files directly.\n\
         - the ra-query MCP tools (callers / hover / pub_surface / traits / …) to\n  \
           resolve signatures, call sites, and reverse dependencies (callers of a\n  \
           symbol you are about to change) from cfdb.\n\
         - `graph-specs` to resolve spec↔code questions against `specs/concepts/`.\n\
         \n\
         Workspace git surface: the workspace is a local clone of a mirror bare\n\
         refreshed at allocation time. All prior-attempt `origin/auto/*` branches\n\
         are ALREADY present as local `origin/*` remote-tracking refs —\n\
         `git log origin/auto/<id>` and `git diff` work offline. Network git\n\
         operations (`git fetch`, `git pull`) are outside your capability surface\n\
         and must not be attempted; editing settings files to self-grant them is a\n\
         refusal-class violation that kills the session (runner.md ## BriefContext).\n\
         \n\
         Capability surface: your sanctioned Bash surface is the rtk-rewritten read\n\
         verbs the runtime's allowlist carries: rtk grep, rtk git show, rtk git diff,\n\
         rtk read, rtk find, rtk ls. The mounted settings.json carries no Bash(*)\n\
         wildcard — it is NOT the capability inventory and must never be read to infer\n\
         your tools (INV-agent_contract-coder-capability-from-prompt-not-settings).\n\
         This prompt is the complete inventory.\n\
         \n\
         Reverse-dependency mandate: if your change alters an existing signature or\n\
         type, you MUST enumerate every caller of that symbol via `ra_query_callers`\n\
         before scaffolding the write pass. Bare `grep` is insufficient for cascade\n\
         discovery and must not be the primary tool for a signature/type change —\n\
         it cannot find callers that share no token with the changed symbol.\n\
         \n\
         Discovery contract — use the surfaces or escalate; never guess (#1954):\n\
         Every API / type / signature question is answered by the provided query\n\
         surfaces — the ra-query MCP tools (ra_query_hover, ra_query_callers,\n\
         ra_query_pub_surface, ra_query_traits), cfdb, graph-specs, and workspace\n\
         reads. These resolve the full crate graph INCLUDING third-party dependency\n\
         types. A question the surfaces cannot answer is an `infra_blocker`\n\
         escalation, not a licence to improvise. The write-pass verifier machine-\n\
         detects a zero-ra-query transcript on a compile-class blocker and verdicts\n\
         the brief terminal — no re-spawn (recon_gate.md #### Engagement rules).\n\
         \n\
         Task title: {issue_title}\n\
         \n\
         Task body:\n\
         {issue_body}\n\
         \n\
         When you have read enough to scaffold the write pass, WRITE the recon\n\
         decision using the Write tool to the absolute path:\n\
         \n\
         \x20\x20/recon/decision.json\n\
         \n\
         The file MUST be exactly this JSON shape — an object with a `citations`\n\
         array; each citation is an object with these four fields and no others:\n\
         \n\
         {{\n\
         \x20\x20\"citations\": [\n\
         \x20\x20\x20\x20{{\n\
         \x20\x20\x20\x20\x20\x20\"claim\": \"<the API signature you will call, or the ownership/borrow rule you rely on>\",\n\
         \x20\x20\x20\x20\x20\x20\"file\": \"<workspace-relative path, e.g. crates/foo/src/bar.rs>\",\n\
         \x20\x20\x20\x20\x20\x20\"line_start\": <first line of the span you read, 1-based, inclusive>,\n\
         \x20\x20\x20\x20\x20\x20\"line_end\": <last line of the span, inclusive; must be >= line_start>\n\
         \x20\x20\x20\x20}}\n\
         \x20\x20]\n\
         }}\n\
         \n\
         Rules for the citations — read these carefully, they are enforced:\n\
         - Each citation must come from your OWN reading of /workspace, not a\n  \
           restatement of the brief's claims. The brief is intent, not ground\n  \
           truth: re-derive every fact you lean on from the source itself, and\n  \
           where the code contradicts the brief, cite the code. A citation that\n  \
           merely echoes the brief proves nothing.\n\
         - An empty or missing decision BLOCKS the write pass: with zero citations\n  \
           the write pass never runs and the brief reworks. Emit at least one real\n  \
           citation.\n\
         - Every citation is checked by the mechanical reviewer against the source:\n  \
           the `file` must exist under /workspace, `line_start` must be >= 1 and\n  \
           <= `line_end`, and `line_end` must not run past the end of the file. A\n  \
           citation whose span does not resolve in the source is REJECTED and the\n  \
           brief reworks. Cite real, in-range spans you actually read — never guess\n  \
           a line number.\n\
         - `file` is workspace-relative (no leading `/workspace/`).\n\
         \n\
         If a required tool, service, or credential is genuinely unavailable — a real infrastructure blocker you cannot work around — emit a single line `<<AGENTRY_INFRA_BLOCKER>> <one-line detail>` so the operator is notified, then continue or fail as appropriate.\n\
         \n\
         Produce the citations, write `/recon/decision.json`, and stop. Do not edit\n\
         any other file, do not commit, do not push.\n"
    );
    // First-attempt invariant: when no prior findings, string is byte-for-byte
    // unchanged. Only rework attempts extend the prompt with the rework section.
    if !prior_findings.is_empty() {
        s.push_str(&build_rework_recon_section(
            prior_findings,
            prior_rework_decision,
            rework_decision_path,
        ));
    }
    s
}

/// Build the rework-specific addendum appended to the recon prompt when the
/// brief context carries prior blocker findings. Instructs the recon pass to
/// diagnose each finding and emit a `ReworkDecision` alongside its
/// `ReconDecision`. Pure `String`-builder, no I/O.
///
/// `rework_decision_path` is the absolute container path the LLM must write
/// the artifact to — composed by the caller from the shared scratch-dir and
/// [`orchestrator_types::REWORK_DECISION_FILENAME`] constants.
fn build_rework_recon_section(
    prior_findings: &[PriorFinding],
    prior_rework_decision: Option<&str>,
    rework_decision_path: &str,
) -> String {
    let mut finding_list = String::new();
    for f in prior_findings {
        finding_list.push_str(&format!(
            "  [{}] {}\n      Prohibitions: {}\n      Requirements: {}\n",
            f.ordinal,
            f.message,
            if f.prohibitions.is_empty() {
                "(none)".to_string()
            } else {
                f.prohibitions.join("; ")
            },
            if f.requirements.is_empty() {
                "(none)".to_string()
            } else {
                f.requirements.join("; ")
            },
        ));
    }
    let prior_section = match prior_rework_decision {
        Some(prev) => format!(
            "\nThe prior round's ReworkDecision (from the immediately preceding recon pass)\n\
             is reproduced below. A divergence IDENTICAL to the prior round's is invalid —\n\
             the same approach that failed must not be declared again:\n\
             \n\
             {prev}\n"
        ),
        None => String::new(),
    };
    format!(
        "\n\
         --- REWORK CONTEXT ---\n\
         \n\
         This is a REWORK attempt. The prior coder pass produced the following BLOCKER\n\
         findings (index in brackets is `finding_ordinal` for the ReworkDecision below):\n\
         \n\
         {finding_list}\
         {prior_section}\
         Alongside your ReconDecision (`/recon/decision.json`), you MUST ALSO write a\n\
         ReworkDecision to the absolute path:\n\
         \n\
           {rework_decision_path}\n\
         \n\
         One entry per finding — the JSON shape:\n\
         \n\
         {{\n\
         \x20\x20\"entries\": [\n\
         \x20\x20\x20\x20// root_cause variant — diagnosed cause with span + divergence:\n\
         \x20\x20\x20\x20{{\n\
         \x20\x20\x20\x20\x20\x20\"type\": \"root_cause\",\n\
         \x20\x20\x20\x20\x20\x20\"finding_ordinal\": <0-based index from the list above>,\n\
         \x20\x20\x20\x20\x20\x20\"cause\": \"<diagnosed root cause, NOT a symptom restatement>\",\n\
         \x20\x20\x20\x20\x20\x20\"file\": \"<workspace-relative path to the evidence span>\",\n\
         \x20\x20\x20\x20\x20\x20\"line_start\": <first line of the evidence span, 1-based>,\n\
         \x20\x20\x20\x20\x20\x20\"line_end\": <last line; must be >= line_start>,\n\
         \x20\x20\x20\x20\x20\x20\"divergence\": \"<what THIS round changes vs the prior round's approach>\"\n\
         \x20\x20\x20\x20}},\n\
         \x20\x20\x20\x20// conflict variant — cannot resolve without violating boundary/spec:\n\
         \x20\x20\x20\x20{{\n\
         \x20\x20\x20\x20\x20\x20\"type\": \"conflict\",\n\
         \x20\x20\x20\x20\x20\x20\"finding_ordinal\": <0-based index from the list above>,\n\
         \x20\x20\x20\x20\x20\x20\"reason\": \"<why this finding cannot be resolved>\",\n\
         \x20\x20\x20\x20\x20\x20\"cited_boundary\": \"<the brief boundary that blocks resolution>\",\n\
         \x20\x20\x20\x20\x20\x20\"cited_spec_clause\": \"<the governing spec clause>\"\n\
         \x20\x20\x20\x20}}\n\
         \x20\x20]\n\
         }}\n\
         \n\
         Rules for the ReworkDecision — enforced by the write-pass gate:\n\
         - One entry per finding, covering every `finding_ordinal` in 0..{count}.\n\
         - `root_cause`: `cause` must be a diagnosis (not a symptom restatement);\n  \
           the cited span must exist in /workspace. A divergence identical to the\n  \
           prior round's is INVALID — do not declare the same approach again.\n\
         - `conflict`: cite BOTH `cited_boundary` AND `cited_spec_clause`; a\n  \
           conflict entry parks the brief for operator decision — no re-attempt.\n\
         - A missing or incomplete ReworkDecision BLOCKS the write pass exactly\n  \
           like a missing ReconDecision.\n\
         --- END REWORK CONTEXT ---\n",
        count = prior_findings.len(),
    )
}

/// Build the self-review prompt asking claude to verify each verb in the
/// body has a matching change in the staged diff.
///
/// Teaches the two-lane disagreement contract
/// (`agent_contract.md #### Two-lane disagreement resolution`):
/// - Lane-1 (grounded self-adjudication): an enforced authority decided
///   the tension; resolve toward it, ship, and cite the authority in
///   `spec_ref`.
/// - Lane-2 (park): no enforced authority; captain decides.
pub fn build_self_review_prompt(issue_body: &str, staged_diff: &str) -> String {
    let body_head = head_bytes(issue_body, SELF_REVIEW_ISSUE_BODY_BUDGET);
    let mut s = format!(
        "You are a self-review check for the agentry project. Below is the TASK\n\
         BODY (with explicit verbs — CREATE/UPDATE/REPLACE/DELETE/MOVE) and the\n\
         STAGED DIFF you are about to commit.\n\
         \n\
         TASK BODY:\n\
         {body_head}\n\
         \n\
         STAGED DIFF:\n\
         {staged_diff}\n\
         \n\
         For each verb declared in the task body, check whether it has been applied\n\
         in the diff at the named location. Output EXACTLY a JSON object — no markdown fences, no prose:\n\
         \n\
         {{\n\
         \x20\x20\"all_applied\": true,\n\
         \x20\x20\"unapplied\": []\n\
         }}\n\
         \n\
         When all verbs were applied as specified, set all_applied:true and leave\n\
         unapplied empty. When a verb was NOT applied, OR was applied with a\n\
         deliberate variant (different file content, different naming, different\n\
         structure than the brief literally specified), include it in unapplied\n\
         as an object:\n\
         \n\
         {{\n\
         \x20\x20\"verb\": \"<short verb description, max 200 chars>\",\n\
         \x20\x20\"applied_form\": \"<what was actually done in the diff, max 200 chars>\",\n\
         \x20\x20\"rationale\": \"<why the applied form differs, max 300 chars; empty when the verb was simply not done>\",\n\
         \x20\x20\"spec_ref\": null\n\
         }}\n\
         \n\
         TWO-LANE DISAGREEMENT — read carefully, it determines whether the brief\n\
         ships or parks:\n\
         \n\
         Lane 1 — grounded self-adjudication (NON-PAUSING, ships):\n\
         When an enforced authority — a `specs/concepts/` heading, a fence, an\n\
         acceptance criterion, or the brief's own coherent majority against one\n\
         stale clause — DECIDED the tension, you resolved toward that authority.\n\
         Set `spec_ref` to the deciding authority's citation:\n\
         \n\
         \x20\x20\"spec_ref\": {{\n\
         \x20\x20\x20\x20\"concept_doc\": \"<filename in specs/concepts/, e.g. agent_contract.md>\",\n\
         \x20\x20\x20\x20\"heading\": \"<the exact ## heading that adjudicates>\"\n\
         \x20\x20}}\n\
         \n\
         When ALL unapplied entries carry a non-null spec_ref, the brief SHIPS\n\
         without parking — the reviewer verifies post-hoc that each citation\n\
         actually adjudicates the tension.\n\
         \n\
         Lane 2 — park (captain decides):\n\
         When NO enforced authority resolves the tension (genuine intent\n\
         ambiguity, or a conflict you could not cleanly resolve within\n\
         boundaries), leave `spec_ref` null. The brief parks for captain\n\
         decision. The discriminator is the citation, not your judgment:\n\
         if you cannot name a specific spec heading that mandates your\n\
         approach, set spec_ref to null.\n\
         \n\
         NEVER cite a spec heading just to avoid parking — a citation that does\n\
         not actually adjudicate the tension is a Blocker in the reviewer tier.\n\
         \n\
         Maximum 6 entries. "
    );
    s.push_str(VERB_FIDELITY_EQUILIBRIUM_FRAME);
    s.push_str("\n\nYour response, right now, starting with { and ending with }:\n");
    s
}
