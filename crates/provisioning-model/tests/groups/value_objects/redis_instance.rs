//! Serde round-trip sanity for the `RedisInstance` value object, including the
//! `host_port: None` case for the DNS-only sccache instance.
//! See specs/concepts/provisioning.md.

use provisioning_model::{RedisInstance, RedisPolicy, RedisRole};

#[test]
fn sccache_instance_round_trips_with_no_host_port() {
    let i = RedisInstance {
        role: RedisRole::Sccache,
        name: "agentry-sccache-redis".to_string(),
        host_port: None,
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: false,
            maxmemory: Some("8gb".to_string()),
            maxmemory_policy: Some("allkeys-lru".to_string()),
            requires_auth: false,
        },
    };
    let json = serde_json::to_string(&i).expect("serialize");
    let back: RedisInstance = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, i);
    assert!(back.host_port.is_none());
}

#[test]
fn state_instance_carries_its_host_port() {
    let i = RedisInstance {
        role: RedisRole::State,
        name: "agentry-dev-redis".to_string(),
        host_port: Some(6380),
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: true,
            maxmemory: Some("4gb".to_string()),
            maxmemory_policy: Some("noeviction".to_string()),
            requires_auth: true,
        },
    };
    let json = serde_json::to_string(&i).expect("serialize");
    let back: RedisInstance = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back.host_port, Some(6380));
    assert_eq!(back, i);
}
