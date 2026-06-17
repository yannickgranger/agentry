//! `resolve_secret_source`: the composition root picks FileSource XOR keepassxc, or
//! none; specifying both backends or a partial keepassxc trio is a usage error. The
//! adapter is constructed but not resolved, so these are deterministic without any
//! real secret files. See specs/concepts/provisioning.md ## SecretSource.

use std::path::Path;

use provisioning_cli::resolve_secret_source;

#[test]
fn no_backend_is_none() {
    let source = resolve_secret_source(None, None, None, None).expect("no conflict");
    assert!(source.is_none(), "no flags should yield no source");
}

#[test]
fn file_backend_is_selected() {
    let source = resolve_secret_source(Some(Path::new("/run/redis.password")), None, None, None)
        .expect("file selects cleanly");
    assert!(
        source.is_some(),
        "--redis-password-file should yield a source"
    );
}

#[test]
fn full_keepassxc_backend_is_selected() {
    let source = resolve_secret_source(
        None,
        Some(Path::new("/run/common.kdbx")),
        Some(Path::new("/run/common.keyx")),
        Some("redis"),
    )
    .expect("full keepassxc selects cleanly");
    assert!(
        source.is_some(),
        "the three --keepassxc-* flags should yield a source"
    );
}

#[test]
fn both_backends_is_a_conflict() {
    // `expect_err` would need the Ok type (`Box<dyn SecretSource>`) to be `Debug`,
    // which a trait object is not — so match the error out.
    match resolve_secret_source(
        Some(Path::new("/run/redis.password")),
        Some(Path::new("/run/common.kdbx")),
        None,
        None,
    ) {
        Err(err) => assert!(err.contains("not both"), "{err}"),
        Ok(_) => panic!("both backends should be a conflict"),
    }
}

#[test]
fn partial_keepassxc_is_an_error() {
    match resolve_secret_source(None, Some(Path::new("/run/common.kdbx")), None, None) {
        Err(err) => assert!(err.contains("together"), "{err}"),
        Ok(_) => panic!("a partial keepassxc trio should error"),
    }
}
