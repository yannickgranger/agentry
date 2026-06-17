//! `redis_args`: the pure derivation of a redis instance's `redis-server` flags from
//! its `RedisPolicy` (+ injected password) — the redis-specific logic of the
//! `ensure_redis` reconcile, testable without podman. The run mechanism it feeds
//! (`run_detached` / `container_exists` / `start`) is shared with `ensure_meili` and
//! live-proven there. Mirrors the justfile `redis-server …` invocations. See
//! specs/concepts/provisioning.md ## PodmanProvisioner.

use provisioning_model::RedisPolicy;
use provisioning_podman::redis_args;

#[test]
fn state_policy_yields_auth_durability_and_eviction_flags() {
    let policy = RedisPolicy {
        appendonly: true,
        maxmemory: Some("4gb".to_string()),
        maxmemory_policy: Some("noeviction".to_string()),
        requires_auth: true,
    };
    assert_eq!(
        redis_args(&policy, Some("s3cret")),
        vec![
            "redis-server",
            "--requirepass",
            "s3cret",
            "--appendonly",
            "yes",
            "--maxmemory",
            "4gb",
            "--maxmemory-policy",
            "noeviction",
        ]
    );
}

#[test]
fn cache_policy_is_passwordless_with_eviction() {
    let policy = RedisPolicy {
        appendonly: false,
        maxmemory: Some("8gb".to_string()),
        maxmemory_policy: Some("allkeys-lru".to_string()),
        requires_auth: false,
    };
    assert_eq!(
        redis_args(&policy, None),
        vec![
            "redis-server",
            "--appendonly",
            "no",
            "--maxmemory",
            "8gb",
            "--maxmemory-policy",
            "allkeys-lru",
        ]
    );
}

#[test]
fn test_policy_is_minimal() {
    let policy = RedisPolicy {
        appendonly: false,
        maxmemory: None,
        maxmemory_policy: None,
        requires_auth: false,
    };
    assert_eq!(
        redis_args(&policy, None),
        vec!["redis-server", "--appendonly", "no"]
    );
}

#[test]
fn auth_required_but_no_password_omits_the_flag() {
    // The adapter rejects this combination before running; `redis_args` simply omits
    // the flag (it never invents an empty password).
    let policy = RedisPolicy {
        appendonly: true,
        maxmemory: None,
        maxmemory_policy: None,
        requires_auth: true,
    };
    let args = redis_args(&policy, None);
    assert!(!args.iter().any(|a| a == "--requirepass"), "{args:?}");
}
