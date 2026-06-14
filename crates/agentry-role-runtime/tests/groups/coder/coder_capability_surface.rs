//! Regression tests pinning the capability-surface statement in the coder and
//! recon prompt outputs (INV-agent_contract-coder-capability-from-prompt-not-settings).

use agentry_role_runtime::prompt::{build_coder_prompt, build_recon_prompt};

#[test]
fn build_coder_prompt_states_capability_surface() {
    // Regression fence (#1765): INV-agent_contract-coder-capability-from-prompt-not-settings.
    // The coder prompt MUST name the sanctioned rtk read verbs as the explicit Bash
    // inventory and MUST state that the mounted settings file is NOT the capability
    // inventory and must never be read to infer capabilities.
    let p = build_coder_prompt("develop", "auto/brf_1765", "", "title", "body", None);
    // Positive enumeration of the sanctioned rtk read verbs.
    assert!(
        p.contains("rtk grep"),
        "coder prompt must name rtk grep as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk git show"),
        "coder prompt must name rtk git show as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk git diff"),
        "coder prompt must name rtk git diff as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk read"),
        "coder prompt must name rtk read as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk find"),
        "coder prompt must name rtk find as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk ls"),
        "coder prompt must name rtk ls as a sanctioned Bash verb"
    );
    // Settings file is NOT the inventory; must never be read to infer tools.
    assert!(
        p.contains("NOT the capability inventory"),
        "coder prompt must state the settings file is NOT the capability inventory"
    );
    assert!(
        p.contains("must never be read to infer"),
        "coder prompt must state the settings file must never be read to infer tools"
    );
    // The invariant name is cited so the session can trace the rule.
    assert!(
        p.contains("INV-agent_contract-coder-capability-from-prompt-not-settings"),
        "coder prompt must cite the governing invariant by name"
    );
    // This prompt is the complete inventory — no need to look elsewhere.
    assert!(
        p.contains("complete inventory"),
        "coder prompt must state it is the complete inventory"
    );
}

#[test]
fn build_recon_prompt_states_capability_surface() {
    // Regression fence (#1765): INV-agent_contract-coder-capability-from-prompt-not-settings.
    // The recon prompt MUST carry the same capability-surface statement as the
    // coder write-pass prompt: sanctioned rtk read verbs enumerated explicitly,
    // settings file declared NOT the inventory and never to be read.
    let p = build_recon_prompt(
        "develop",
        "auto/brf_1765",
        "title",
        "body",
        &[],
        None,
        "/recon/rework_decision.json",
    );
    // Positive enumeration of the sanctioned rtk read verbs.
    assert!(
        p.contains("rtk grep"),
        "recon prompt must name rtk grep as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk git show"),
        "recon prompt must name rtk git show as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk git diff"),
        "recon prompt must name rtk git diff as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk read"),
        "recon prompt must name rtk read as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk find"),
        "recon prompt must name rtk find as a sanctioned Bash verb"
    );
    assert!(
        p.contains("rtk ls"),
        "recon prompt must name rtk ls as a sanctioned Bash verb"
    );
    // Settings file is NOT the inventory; must never be read to infer tools.
    assert!(
        p.contains("NOT the capability inventory"),
        "recon prompt must state the settings file is NOT the capability inventory"
    );
    assert!(
        p.contains("must never be read to infer"),
        "recon prompt must state the settings file must never be read to infer tools"
    );
    // The invariant name is cited so the session can trace the rule.
    assert!(
        p.contains("INV-agent_contract-coder-capability-from-prompt-not-settings"),
        "recon prompt must cite the governing invariant by name"
    );
    // This prompt is the complete inventory — no need to look elsewhere.
    assert!(
        p.contains("complete inventory"),
        "recon prompt must state it is the complete inventory"
    );
    // First-attempt invariant: rework section must NOT appear.
    assert!(
        !p.contains("REWORK CONTEXT"),
        "first-attempt recon prompt must not contain rework section"
    );
}
