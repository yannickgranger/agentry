//! F2 regression guard: the resolver READER and the intake WRITER must derive
//! the cfdb keyspace path from the same config-driven `cache_root`. The writer
//! (`intake_validation::ensure_target_extracted`) writes its cfdb keyspace to
//! `cache_root/cfdb/<slug>`; the reader
//! (`anchor_resolver::ResolverContext::for_target_repo`) must query that exact
//! directory. Before #735 the reader used a hardcoded absolute cfdb root
//! while the writer used the work-root — the refresh wrote a directory the
//! resolver never read.

use orchestrator_runtime::anchor_resolver::ResolverContext;
use std::path::Path;

#[test]
fn resolver_cfdb_db_matches_writer_keyspace_dir() {
    let cache_root = Path::new("/cache");
    let ctx = ResolverContext::for_target_repo("yg/agentry", cache_root);
    // Exactly the path ensure_target_extracted writes its cfdb keyspace to:
    // `req.cache_root.join("cfdb").join(&slug)`. Writer dir == reader dir.
    assert_eq!(ctx.cfdb_db, cache_root.join("cfdb").join("yg_agentry"));
}
