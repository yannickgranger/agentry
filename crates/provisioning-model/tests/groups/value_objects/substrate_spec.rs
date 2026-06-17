//! Serde round-trip sanity for the `SubstrateSpec` aggregate root, including
//! the redis-trio composition and the deny_unknown_fields guard.
//! See specs/concepts/provisioning.md.

use provisioning_model::{
    ImageRef, MeiliManifest, NetworkSpec, RedisInstance, RedisPolicy, RedisRole, SccacheSpec,
    SidecarSpec, SubstrateSpec,
};

fn redis(role: RedisRole, name: &str, host_port: Option<u16>, appendonly: bool) -> RedisInstance {
    RedisInstance {
        role,
        name: name.to_string(),
        host_port,
        container_port: 6379,
        policy: RedisPolicy {
            appendonly,
            maxmemory: None,
            maxmemory_policy: None,
            requires_auth: matches!(role, RedisRole::State),
        },
    }
}

fn sample() -> SubstrateSpec {
    SubstrateSpec {
        network: NetworkSpec {
            name: "agentry-net".to_string(),
        },
        redis: vec![
            redis(RedisRole::State, "agentry-dev-redis", Some(6380), true),
            redis(RedisRole::Sccache, "agentry-sccache-redis", None, false),
            redis(RedisRole::Test, "agentry-test-redis", Some(6381), false),
        ],
        redis_image: ImageRef::from("docker.io/library/redis:7-alpine"),
        meili: MeiliManifest {
            name: "agentry-meilisearch".to_string(),
            image: ImageRef::from("getmeili/meilisearch:v1.10"),
            host_port: 7700,
            container_port: 7700,
        },
        sidecar: SidecarSpec {
            image: ImageRef::from("ra-query-sidecar"),
            mcp_port: 3000,
            mcp_path: "/mcp".to_string(),
        },
        sccache: SccacheSpec {
            enabled: true,
            key_prefix: "agentry".to_string(),
            redis_instance: RedisRole::Sccache,
        },
        images: vec![],
    }
}

#[test]
fn round_trips_the_whole_substrate() {
    let s = sample();
    let json = serde_json::to_string(&s).expect("serialize");
    let back: SubstrateSpec = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, s);
}

#[test]
fn carries_the_redis_trio() {
    let s = sample();
    assert_eq!(s.redis.len(), 3);
    let roles: Vec<RedisRole> = s.redis.iter().map(|i| i.role).collect();
    assert!(roles.contains(&RedisRole::State));
    assert!(roles.contains(&RedisRole::Sccache));
    assert!(roles.contains(&RedisRole::Test));
}

#[test]
fn deny_unknown_fields_rejects_extra_key() {
    let mut json = serde_json::to_value(sample()).expect("to_value");
    json.as_object_mut()
        .expect("object")
        .insert("bogus".to_string(), serde_json::json!(1));
    let raw = serde_json::to_string(&json).expect("serialize");
    assert!(serde_json::from_str::<SubstrateSpec>(&raw).is_err());
}
