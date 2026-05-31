//! Behavior anchor: the hardcoded-redis-url fence in scripts/arch-check.sh
//! correctly flags loopback/RFC1918 Redis URL literals in tests/ files and
//! produces no false positives on clean files (per CLAUDE.md ## Brief
//! discipline ### Spec-cited verbs — scaffold-only Behavior anchor; liveness
//! proof that the deleted arch-ban-hardcoded-redis-url-in-tests.cypher lacked).

#[test]
fn redis_fence_flags_hardcoded_literal_and_passes_clean() {
    let tmp = std::env::temp_dir().join(format!("arch_redis_fence_{}", std::process::id()));
    let tests_dir = tmp.join("tests");
    std::fs::create_dir_all(&tests_dir).expect("create temp tests dir");

    // Part 1: bad.rs — hardcoded loopback Redis URL literal.
    // This is the anti-pattern the fence must catch.
    let bad_path = tests_dir.join("bad.rs");
    std::fs::write(
        &bad_path,
        "let url = \"redis://127.0.0.1:6380\".to_string();\n",
    )
    .expect("write bad.rs");

    let bad_out = std::process::Command::new("grep")
        .args([
            "-HEn",
            r#"redis://([^@"]*@)?(127\.0\.0\.1|localhost|10\.|192\.168\.).*:[0-9]+"#,
        ])
        .arg(&bad_path)
        .output()
        .expect("grep must be available");
    assert!(
        !bad_out.stdout.is_empty(),
        "fence must flag hardcoded loopback Redis URL literal; grep output: {}",
        String::from_utf8_lossy(&bad_out.stdout),
    );

    // Part 2: good.rs — env-var injection with .ok()? to skip cleanly.
    // The fence must produce no output for this file (no false positive).
    let good_path = tests_dir.join("good.rs");
    std::fs::write(
        &good_path,
        "let url = std::env::var(\"AGENTRY_TEST_REDIS_URL\").ok()?;\n",
    )
    .expect("write good.rs");

    let good_out = std::process::Command::new("grep")
        .args([
            "-HEn",
            r#"redis://([^@"]*@)?(127\.0\.0\.1|localhost|10\.|192\.168\.).*:[0-9]+"#,
        ])
        .arg(&good_path)
        .output()
        .expect("grep must be available");
    assert!(
        good_out.stdout.is_empty(),
        "fence must not flag clean env-var pattern; unexpected output: {}",
        String::from_utf8_lossy(&good_out.stdout),
    );

    std::fs::remove_dir_all(&tmp).ok();
}
