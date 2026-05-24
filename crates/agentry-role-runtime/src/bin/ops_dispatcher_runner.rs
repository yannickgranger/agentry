fn main() -> anyhow::Result<()> {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    tracing::info!("ops-dispatcher: not yet implemented");
    Ok(())
}
