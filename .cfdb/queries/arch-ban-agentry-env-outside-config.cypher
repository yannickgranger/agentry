// arch-ban-agentry-env-outside-config.cypher — ban AGENTRY_-prefixed env
// name literals outside the architecturally-legitimate boundaries of the
// env-var system documented in specs/concepts/configuration.md.
//
// Spec source: specs/concepts/configuration.md (env-system architecture
// prose under the # Configuration H1)
//
// Rationale: the typed Config (orchestrator_infra::config::Config) is
// the SOLE source of truth for runtime AGENTRY_-prefixed configuration.
// Loaded once at binary startup via figment (defaults -> TOML -> env,
// AGENTRY_ prefix, __ section delimiter). Any std::env::var("AGENTRY_...")
// read OUTSIDE the legit boundaries below is split-brain.
//
// LEGITIMATE BOUNDARIES (exempted below):
//   Layer 1: orchestrator-infra/src/config.rs (canonical loader; also
//     emits AGENTRY_REDIS__URL / AGENTRY_SIGNING__KEY_PATH back to env
//     post-extract for subprocess inheritance — closes the previous
//     Layer 2 bridge in captain_dispatch_env.rs which is now deleted)
//   Layer 3: execution-podman/src/spawner/ (container --env injection — the
//     spawner tree folded into the execution-podman adapter, the §722-S3
//     keystone; this is the same Layer-3 boundary, now in its own crate)
//   Layer 4: agentry-role-runtime crate (runner-boundary env reads)
//   Out-of-bucket: coder-precommit crate (separate workspace member)
//   Out-of-bucket: orchestrator-types/src/build_provenance.rs
//     (BUILDTIME metadata via option_env! — AGENTRY_GIT_SHA, AGENTRY_BUILD_TS;
//      set at compile time by captain-redeploy.sh, not runtime config)
//
// Filters:
// - l.is_test = false: production source only
// - Regex matches AGENTRY_ followed by uppercase + digits + underscore.
//   Doc comments are syn::Attribute, not syn::Lit::Str, so cfdb does
//   not extract them as :Literal.

MATCH (l:Literal)
WHERE l.value =~ '^AGENTRY_[A-Z][A-Z0-9_]*$'
  AND l.is_test = false
  AND l.crate <> 'agentry-role-runtime'
  AND l.crate <> 'coder-precommit'
  AND NOT l.file =~ '.*/orchestrator-infra/src/config.rs$'
  AND NOT l.file =~ '.*/execution-podman/src/spawner(/[^/]+)?.rs$'
  AND NOT l.file =~ '.*/orchestrator-types/src/build_provenance.rs$'
RETURN l.value, l.crate, l.file, l.line
