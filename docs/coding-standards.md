# Coder coding standards

The coder's standing orders. **Injected verbatim into the coder system prompt**
by `build_coder_prompt` (`crates/agentry-role-runtime/src/prompt.rs`) — the
coder does not read this file at runtime; it arrives in the prompt. The hard
items are enforced by the reviewer-mechanical fence
(`specs/concepts/reviewer_fence.md`); this list tells the coder how to write
code that clears that fence on the first pass.

- **Write the simplest implementation that satisfies the verbs. Nothing more.**
  No speculative abstraction, no unused generality, no "while I'm here." The
  smallest change that delivers the intent is the correct change.
- **Cognitive complexity < 15 is a hard wall, not a budget.** There is no
  headroom to spend. Nearing it means the design is wrong — extract a function,
  never add another branch. Enforced by `reviewer_fence.md ## FenceKind`
  (`Complexity`).
- **Discover by reading + ra-query / cfdb / graph-specs — never bare grep, never
  compile to explore.** Before changing any shared signature or type, enumerate
  every caller with `ra_query_callers`; bare grep misses the cascade. Use
  `graph-specs` for spec↔code questions.
- **No `.unwrap()` / `.expect()` / `panic!` in `src/`.** Return a typed error.
- **Rich enums over `bool`** for any outcome that carries meaning.
- **Stay inside the verbs' scope.** Do not scaffold new abstractions or wander
  into unrelated files. A new top-level `pub` type needs its `## <TypeName>`
  heading in `specs/concepts/` — if no draft exists to promote, park it for the
  Captain rather than shipping it headingless.
