use agentry_role_runtime::claude::infra_blocker_signal;
use serde_json::json;

fn assistant_text_line(text: &str) -> String {
    json!({
        "type": "assistant",
        "message": {
            "content": [
                { "type": "text", "text": text }
            ]
        }
    })
    .to_string()
}

#[test]
fn infra_blocker_signal_detects_anchored_sentinel() {
    let line = assistant_text_line("<<AGENTRY_INFRA_BLOCKER>> redis 6380 unreachable");
    assert_eq!(
        infra_blocker_signal(&line),
        Some("redis 6380 unreachable".to_string())
    );
}

#[test]
fn infra_blocker_signal_ignores_mid_sentence_mention() {
    let line = assistant_text_line(
        "I will emit <<AGENTRY_INFRA_BLOCKER>> if I see a problem",
    );
    assert_eq!(infra_blocker_signal(&line), None);
}

#[test]
fn infra_blocker_signal_ignores_non_assistant_line() {
    let line = json!({
        "type": "result",
        "result": "<<AGENTRY_INFRA_BLOCKER>> something"
    })
    .to_string();
    assert_eq!(infra_blocker_signal(&line), None);
}
