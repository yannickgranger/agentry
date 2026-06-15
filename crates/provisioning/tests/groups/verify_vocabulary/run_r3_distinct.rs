//! R3's pure pairwise-distinct model check: `run_r3_distinct` over the redis
//! trio. See specs/concepts/provisioning.md ## CrossWriteResult.

use provisioning::{run_r3_distinct, CheckOutcome};
use provisioning_model::{RedisInstance, RedisPolicy, RedisRole};

fn instance(role: RedisRole, name: &str, host_port: Option<u16>) -> RedisInstance {
    RedisInstance {
        role,
        name: name.to_string(),
        host_port,
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: false,
            maxmemory: None,
            maxmemory_policy: None,
            requires_auth: false,
        },
    }
}

/// The canonical trio: distinct roles, names, and published ports (sccache is
/// DNS-only, so its `host_port` is absent — not a collision).
fn canonical_trio() -> Vec<RedisInstance> {
    vec![
        instance(RedisRole::State, "agentry-dev-redis", Some(6380)),
        instance(RedisRole::Sccache, "agentry-sccache-redis", None),
        instance(RedisRole::Test, "agentry-test-redis", Some(6381)),
    ]
}

#[test]
fn canonical_trio_is_distinct() {
    let check = run_r3_distinct(&canonical_trio());
    assert_eq!(check.id, "R3:distinct");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[test]
fn duplicate_role_fails() {
    let trio = vec![
        instance(RedisRole::State, "agentry-dev-redis", Some(6380)),
        instance(RedisRole::State, "agentry-other-redis", Some(6381)),
    ];
    match run_r3_distinct(&trio).outcome {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("role"), "{actual}"),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn duplicate_name_fails() {
    let trio = vec![
        instance(RedisRole::State, "agentry-dev-redis", Some(6380)),
        instance(RedisRole::Test, "agentry-dev-redis", Some(6381)),
    ];
    match run_r3_distinct(&trio).outcome {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("name"), "{actual}"),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn duplicate_published_port_fails() {
    let trio = vec![
        instance(RedisRole::State, "agentry-dev-redis", Some(6380)),
        instance(RedisRole::Test, "agentry-test-redis", Some(6380)),
    ];
    match run_r3_distinct(&trio).outcome {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("host_port"), "{actual}"),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn two_dns_only_instances_do_not_collide_on_absent_port() {
    // Absent host_port (DNS-only) is not a published-port collision; only the
    // duplicate role is. Asserts filter_map drops the `None`s before the check.
    let trio = vec![
        instance(RedisRole::Sccache, "a", None),
        instance(RedisRole::Sccache, "b", None),
    ];
    match run_r3_distinct(&trio).outcome {
        CheckOutcome::Fail { actual, .. } => {
            assert!(actual.contains("role"), "{actual}");
            assert!(!actual.contains("host_port"), "{actual}");
        }
        other => panic!("expected Fail, got {other:?}"),
    }
}
