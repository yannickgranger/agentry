// arch-ban-pub-fn-in-lib-rs.cypher — ban pub fn declarations directly in
// any workspace crate's lib.rs.
//
// Rationale: lib.rs must contain only pub mod declarations and crate-level
// doc. pub fn items declared directly in lib.rs create an implicit flat
// namespace that hides module ownership and leaks implementation detail into
// the crate root surface. All public functions must live in their owning
// module (per .audits/agentry-role-runtime/03-rfc.md ## D6).
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (i:Item)
WHERE i.file =~ '.*/src/lib.rs$'
  AND i.kind = 'fn'
  AND i.visibility = 'pub'
RETURN i.qname, i.file, i.line
