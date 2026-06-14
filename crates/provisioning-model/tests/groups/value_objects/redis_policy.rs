//! Serde round-trip sanity for the `RedisPolicy` value object, including the
//! optional memory caps and the no-secret-in-manifest guard.
//! See specs/concepts/provisioning.md.

use provisioning_model::RedisPolicy;

#[test]
fn state_policy_round_trips() {
    let p = RedisPolicy {
        appendonly: true,
        maxmemory: Some("4gb".to_string()),
        maxmemory_policy: Some("noeviction".to_string()),
        requires_auth: true,
    };
    let json = serde_json::to_string(&p).expect("serialize");
    let back: RedisPolicy = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, p);
}

#[test]
fn test_instance_policy_has_no_memory_caps() {
    let p = RedisPolicy {
        appendonly: false,
        maxmemory: None,
        maxmemory_policy: None,
        requires_auth: false,
    };
    let json = serde_json::to_string(&p).expect("serialize");
    let back: RedisPolicy = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, p);
    assert!(back.maxmemory.is_none());
    assert!(back.maxmemory_policy.is_none());
}

#[test]
fn deny_unknown_fields_rejects_an_embedded_password() {
    // The secret never lives in the manifest — `requires_auth` is the posture
    // flag, the password is owned by configuration.md ## RedisConfig. An
    // embedded `password` key is rejected, structurally.
    let json = r#"{"appendonly":true,"maxmemory":null,"maxmemory_policy":null,"requires_auth":true,"password":"hunter2"}"#;
    assert!(serde_json::from_str::<RedisPolicy>(json).is_err());
}
