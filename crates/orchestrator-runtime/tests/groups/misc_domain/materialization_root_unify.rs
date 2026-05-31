//! Regression guard: the resolver READER and the materialize() WRITER must
//! agree on the cfdb keyspace directory. materialize() writes cfdb to
//! `<root>/cfdb`, where `root` is the per-(slug, sha) snapshot root; the reader
//! (`anchor_resolver::ResolverContext::for_target_repo`) must query that exact
//! directory. Writer dir == reader dir.

use orchestrator_runtime::anchor_resolver::ResolverContext;
use orchestrator_runtime::materialization::{snapshot_root, Materialization};
use orchestrator_types::CommitSha;
use std::path::Path;
use std::str::FromStr;

// A valid 40-char lowercase-hex SHA; a branch name would not parse.
const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn resolver_cfdb_db_matches_writer_keyspace_dir() {
    let cache_root = Path::new("/cache");
    let commit_sha = CommitSha::from_str(SHA).expect("valid 40-char hex sha");
    let root = snapshot_root(cache_root, "yg_agentry", &commit_sha);
    let m = Materialization {
        commit_sha,
        root: root.clone(),
        slug: "yg_agentry".to_string(),
    };
    let ctx = ResolverContext::for_target_repo("yg/agentry", &m);
    // Exactly the path materialize() writes its cfdb keyspace to:
    // `root.join("cfdb")`. Writer dir == reader dir.
    assert_eq!(ctx.cfdb_db, root.join("cfdb"));
}
