//! R2's comparison rule: `RedisConfigResult::evaluate(&RedisPolicy)` -> `CheckOutcome`.
//! The #1268/#1270 ENOSPC guard: a redis instance's runtime policy (read via
//! `CONFIG GET`) vs the declared model. See specs/concepts/provisioning.md.

use provisioning::{CheckOutcome, RedisConfigResult};
use provisioning_model::RedisPolicy;

const FOUR_GB: u64 = 4 * 1_024 * 1_024 * 1_024;
const EIGHT_GB: u64 = 8 * 1_024 * 1_024 * 1_024;

/// The state instance's declared policy: durable AOF, 4gb ceiling, noeviction.
fn state_policy() -> RedisPolicy {
    RedisPolicy {
        appendonly: true,
        maxmemory: Some("4gb".to_string()),
        maxmemory_policy: Some("noeviction".to_string()),
        requires_auth: true,
    }
}

/// The sccache instance's declared policy: no AOF, 8gb ceiling, allkeys-lru.
fn sccache_policy() -> RedisPolicy {
    RedisPolicy {
        appendonly: false,
        maxmemory: Some("8gb".to_string()),
        maxmemory_policy: Some("allkeys-lru".to_string()),
        requires_auth: false,
    }
}

#[test]
fn observed_matching_state_policy_passes() {
    let observed = RedisConfigResult::Observed {
        appendonly: true,
        maxmemory: FOUR_GB,
        maxmemory_policy: "noeviction".to_string(),
    };
    assert_eq!(observed.evaluate(&state_policy()), CheckOutcome::Pass);
}

#[test]
fn human_maxmemory_normalizes_to_runtime_bytes() {
    // declared "8gb" matches the runtime byte count exactly (1024³ basis).
    let observed = RedisConfigResult::Observed {
        appendonly: false,
        maxmemory: EIGHT_GB,
        maxmemory_policy: "allkeys-lru".to_string(),
    };
    assert_eq!(observed.evaluate(&sccache_policy()), CheckOutcome::Pass);
}

#[test]
fn appendonly_off_on_state_fails_naming_appendonly() {
    // The exact #1268/#1270 shape: the durable instance silently lost its AOF.
    let observed = RedisConfigResult::Observed {
        appendonly: false,
        maxmemory: FOUR_GB,
        maxmemory_policy: "noeviction".to_string(),
    };
    match observed.evaluate(&state_policy()) {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("appendonly"), "{actual}"),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn eviction_policy_drift_on_cache_fails() {
    // sccache running noeviction instead of allkeys-lru: it grows unbounded.
    let observed = RedisConfigResult::Observed {
        appendonly: false,
        maxmemory: EIGHT_GB,
        maxmemory_policy: "noeviction".to_string(),
    };
    match observed.evaluate(&sccache_policy()) {
        CheckOutcome::Fail { actual, .. } => {
            assert!(actual.contains("maxmemory-policy"), "{actual}");
        }
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn maxmemory_ceiling_drift_fails_naming_maxmemory() {
    let observed = RedisConfigResult::Observed {
        appendonly: true,
        maxmemory: EIGHT_GB, // declared 4gb
        maxmemory_policy: "noeviction".to_string(),
    };
    match observed.evaluate(&state_policy()) {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("maxmemory"), "{actual}"),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn absent_declared_ceiling_and_policy_expect_redis_defaults() {
    // The test instance declares neither — expect maxmemory 0, policy noeviction.
    let test_policy = RedisPolicy {
        appendonly: false,
        maxmemory: None,
        maxmemory_policy: None,
        requires_auth: false,
    };
    let observed = RedisConfigResult::Observed {
        appendonly: false,
        maxmemory: 0,
        maxmemory_policy: "noeviction".to_string(),
    };
    assert_eq!(observed.evaluate(&test_policy), CheckOutcome::Pass);
}

#[test]
fn auth_required_degrades() {
    assert!(matches!(
        RedisConfigResult::AuthRequired.evaluate(&state_policy()),
        CheckOutcome::Degraded { .. }
    ));
}

#[test]
fn unreachable_fails_carrying_detail() {
    let observed = RedisConfigResult::Unreachable {
        detail: "connection refused".to_string(),
    };
    match observed.evaluate(&state_policy()) {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("connection refused")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn unparseable_declared_maxmemory_degrades() {
    // A manifest error (not a runtime fault) must not read as a false ENOSPC Fail.
    let bad = RedisPolicy {
        appendonly: true,
        maxmemory: Some("banana".to_string()),
        maxmemory_policy: Some("noeviction".to_string()),
        requires_auth: true,
    };
    let observed = RedisConfigResult::Observed {
        appendonly: true,
        maxmemory: FOUR_GB,
        maxmemory_policy: "noeviction".to_string(),
    };
    assert!(matches!(
        observed.evaluate(&bad),
        CheckOutcome::Degraded { .. }
    ));
}

#[test]
fn round_trips_serde() {
    for r in [
        RedisConfigResult::Observed {
            appendonly: true,
            maxmemory: FOUR_GB,
            maxmemory_policy: "noeviction".to_string(),
        },
        RedisConfigResult::AuthRequired,
        RedisConfigResult::Unreachable {
            detail: "x".to_string(),
        },
    ] {
        let json = serde_json::to_string(&r).expect("serialize");
        let back: RedisConfigResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, r);
    }
}
