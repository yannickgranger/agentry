//! `redis_args`: the pure derivation of a redis instance's NON-SECRET
//! `redis-server` flags from its `RedisPolicy` — the redis-specific logic of the
//! `ensure_redis` reconcile, testable without podman. The auth secret is NEVER on
//! argv (RFC §6.1): when the instance requires auth the command runs
//! `redis-server /etc/redis/redis.conf …`, with `requirepass` supplied by the
//! mounted 0600 conf, so this pure fn carries no password at all. Mirrors the
//! justfile `redis-server …` invocations. See
//! specs/concepts/provisioning.md ## PodmanProvisioner.

use provisioning_model::RedisPolicy;
use provisioning_podman::redis_args;

#[test]
fn state_policy_runs_against_the_conf_no_password_on_argv() {
    let policy = RedisPolicy {
        appendonly: true,
        maxmemory: Some("4gb".to_string()),
        maxmemory_policy: Some("noeviction".to_string()),
        requires_auth: true,
    };
    let args = redis_args(&policy, Some("/etc/redis/redis.conf"));
    assert_eq!(
        args,
        vec![
            "redis-server",
            "/etc/redis/redis.conf",
            "--appendonly",
            "yes",
            "--maxmemory",
            "4gb",
            "--maxmemory-policy",
            "noeviction",
        ]
    );
    // The off-argv guarantee: no `--requirepass` and no secret anywhere in argv.
    assert!(
        !args.iter().any(|a| a == "--requirepass"),
        "secret leaked onto argv: {args:?}"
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
fn redis_args_never_emits_a_secret_flag() {
    // Regardless of policy, `redis_args` never puts `--requirepass` (or any secret)
    // on argv — that moved to the mounted 0600 redis.conf (RFC §6.1).
    let policy = RedisPolicy {
        appendonly: true,
        maxmemory: None,
        maxmemory_policy: None,
        requires_auth: true,
    };
    let args = redis_args(&policy, Some("/etc/redis/redis.conf"));
    assert!(!args.iter().any(|a| a == "--requirepass"), "{args:?}");
}
