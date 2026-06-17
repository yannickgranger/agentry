//! Materialize the redis auth secret into a host `redis.conf` mounted into the
//! state instance — the off-argv create mechanism (RFC §6.1). The secret reaches
//! redis via `requirepass` in a 0600 file mounted read-only, NEVER on the container
//! argv (which `/proc/<pid>/cmdline` and — persistently — `podman inspect
//! .Config.Cmd` would expose; the security CONTEST the mounted conf resolves). See
//! `specs/concepts/provisioning.md ## PodmanProvisioner`.

use std::path::{Path, PathBuf};

/// The in-container path the generated `redis.conf` is mounted at; the auth
/// instance is run as `redis-server /etc/redis/redis.conf …`.
pub const REDIS_CONF_CONTAINER_PATH: &str = "/etc/redis/redis.conf";

/// The persistent host path for an instance's generated `redis.conf`, under the
/// XDG data dir (`$XDG_DATA_HOME`, else `~/.local/share`) — persistent across a
/// reboot (unlike `/tmp`), so a container restart still finds the conf it was
/// created with. Provisioning-owned (`agentry/provisioning/`), distinct from the
/// daemon's `~/.config/agentry` config surface (the config-file-name fence).
pub(crate) fn redis_conf_path(instance_name: &str) -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                .join(".local")
                .join("share")
        });
    base.join("agentry")
        .join("provisioning")
        .join(format!("{instance_name}.conf"))
}

/// Write `requirepass <password>` to `path` at mode 0600 (creating parent dirs),
/// returning the host path's readiness via `Ok(())`. The plaintext secret lives
/// only in this 0600 file — the same trust class as `redis.password` — never on
/// any argv. Mirrors `load_signing_key`'s write-then-chmod pattern. On non-unix the
/// mode is not enforced (the substrate is podman-on-linux).
///
/// The value is written as a redis double-quoted string so the password redis
/// parses is byte-identical to the resolved token regardless of spaces or special
/// characters — the create side of RFC §6.1's byte-identical create/connect
/// contract (the connect side percent-encodes the same trimmed token into the URL).
pub fn write_redis_conf(path: &Path, password: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        path,
        format!("requirepass {}\n", quote_conf_value(password)),
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Render `value` as a redis double-quoted conf string: wrap in `"…"` and escape
/// the only two bytes that would otherwise terminate or mis-parse the quoted token
/// (`\` and `"`). redis's conf parser (`sdssplitargs`) unescapes these back to the
/// exact byte sequence, so the requirepass value it loads equals the resolved token
/// — even when the token contains a space, `#`, `\`, or `"` that the unquoted form
/// would split or truncate.
fn quote_conf_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}
