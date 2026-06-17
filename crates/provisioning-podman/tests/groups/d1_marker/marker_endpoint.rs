//! `marker_endpoint`: the State-role instance's auth-aware endpoint for the D1
//! post-boot marker read. Pure — no redis. Built byte-identically to R1's authed
//! URL, so the marker read authenticates the same way; asserted property-wise
//! (`@` / `%40` / port), not as a literal URL, per the hardcoded-redis-url fence.

use provisioning::RedactedPassword;
use provisioning_model::{
    ImageRef, MeiliManifest, NetworkSpec, RedisInstance, RedisPolicy, RedisRole, SccacheSpec,
    SidecarSpec, SubstrateSpec,
};
use provisioning_podman::marker_endpoint;

fn instance(
    role: RedisRole,
    name: &str,
    host_port: Option<u16>,
    requires_auth: bool,
) -> RedisInstance {
    RedisInstance {
        role,
        name: name.to_string(),
        host_port,
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: false,
            maxmemory: None,
            maxmemory_policy: None,
            requires_auth,
        },
    }
}

fn spec_with(redis_list: Vec<RedisInstance>) -> SubstrateSpec {
    SubstrateSpec {
        network: NetworkSpec {
            name: "agentry-net".to_string(),
        },
        redis: redis_list,
        redis_image: ImageRef::from("docker.io/library/redis:7-alpine"),
        meili: MeiliManifest {
            name: "agentry-meilisearch".to_string(),
            image: ImageRef::from("getmeili/meilisearch:v1.10"),
            host_port: 7700,
            container_port: 7700,
        },
        sidecar: SidecarSpec {
            image: ImageRef::from("agentry-ra-query:dev"),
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
fn state_instance_authed_endpoint_carries_percent_encoded_userinfo() {
    let spec = spec_with(vec![
        instance(RedisRole::State, "agentry-dev-redis", Some(6380), true),
        instance(RedisRole::Test, "agentry-test-redis", Some(6381), false),
    ]);
    // Special characters prove the password is percent-encoded into the URL.
    let pw = RedactedPassword::new("p@ss:word".to_string());

    let endpoint = marker_endpoint(&spec, Some(&pw)).expect("state endpoint built");

    // The state instance's endpoint, authenticated (userinfo `@`) at its port.
    assert!(
        endpoint.contains(":6380") && endpoint.contains('@'),
        "marker endpoint should be the authed state instance: {endpoint}"
    );
    // ...with the secret percent-encoded (`@` -> `%40`), never the raw bytes.
    assert!(
        endpoint.contains("%40"),
        "secret must be percent-encoded: {endpoint}"
    );
    assert!(
        !endpoint.contains("p@ss"),
        "raw secret must never appear in the endpoint: {endpoint}"
    );
}

#[test]
fn no_state_instance_yields_none() {
    let spec = spec_with(vec![instance(
        RedisRole::Test,
        "agentry-test-redis",
        Some(6381),
        false,
    )]);
    assert!(marker_endpoint(&spec, None).is_none());
}

#[test]
fn requires_auth_state_with_no_password_connects_plain() {
    let spec = spec_with(vec![instance(
        RedisRole::State,
        "agentry-dev-redis",
        Some(6380),
        true,
    )]);
    let endpoint = marker_endpoint(&spec, None).expect("state endpoint built");
    assert!(
        endpoint.contains(":6380") && !endpoint.contains('@'),
        "with no resolved secret the endpoint connects plain: {endpoint}"
    );
}
