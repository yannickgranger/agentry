/// Marker type that anchors the `orchestration.md ##
/// BriefExecutionDriver` spec H2 against the per-brief
/// team-orchestration loop in [`handle_brief`]. RFC v4 step 8 — the
/// BriefExecutionDriver concept describes the per-brief responsibility
/// of walking the team's role graph from entry to terminal verdict
/// (spawning role-runners, routing messages between roles per the
/// topology's `message_graph`, observing per-role verdicts, applying
/// the rework loop). The marker exists so graph-specs can resolve the
/// H2 to a pub item; a future PR may refactor [`handle_brief`] into an
/// impl block on this type.
///
/// `#[allow(dead_code)]` is the council-ratified post-review P5c
/// signal — see [`BriefSequencer`] above for the rationale.
#[allow(dead_code)]
pub struct BriefExecutionDriver;
