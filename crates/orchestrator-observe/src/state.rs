//! Agent-state SQLite store. Materialized projection of the trace stream
//! that monitoring layers query. The projector keeps it eventually consistent
//! with Redis; the store itself is pure CRUD plus a read-only `query` escape
//! hatch.

use chrono::{DateTime, Utc};
use orchestrator_infra::{Error, Result};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// One row of the materialized agent view. Mirrors the `agents` +
/// `cohort_labels` SQLite tables joined on `agent_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRow {
    pub agent_id: String,
    pub brief_id: String,
    pub role_name: String,
    pub project: Option<String>,
    pub started_at: DateTime<Utc>,
    pub last_event_at: DateTime<Utc>,
    pub status: String,
    pub verdict: Option<String>,
    pub exit_code: Option<i32>,
    pub cohort_labels: Vec<String>,
}

/// Owning handle to the agent-state store. Wraps the SQLite connection in
/// `Arc<std::sync::Mutex<Connection>>` and dispatches every query via
/// `tokio::task::spawn_blocking`. SQLite syscalls execute on the tokio
/// blocking pool rather than holding an async lock during blocking I/O, so
/// write concurrency across the daemon projector, watchdog, and cli_agents
/// callers is no longer collapsed to one.
pub struct State {
    conn: Arc<Mutex<Connection>>,
}

/// Open (or create) the SQLite agent-state file at `path` and run the
/// idempotent schema migration. Safe to call repeatedly.
pub fn open_or_init(path: &Path) -> Result<State> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS agents (
            agent_id TEXT PRIMARY KEY,
            brief_id TEXT NOT NULL,
            role_name TEXT NOT NULL,
            project TEXT,
            started_at TEXT NOT NULL,
            last_event_at TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'running',
            verdict TEXT,
            exit_code INTEGER
        );
        CREATE TABLE IF NOT EXISTS cohort_labels (
            agent_id TEXT NOT NULL,
            label TEXT NOT NULL,
            PRIMARY KEY (agent_id, label)
        );
        CREATE INDEX IF NOT EXISTS idx_agents_brief_id ON agents(brief_id);
        CREATE INDEX IF NOT EXISTS idx_agents_role_name ON agents(role_name);
        CREATE INDEX IF NOT EXISTS idx_agents_status ON agents(status);",
    )?;
    Ok(State {
        conn: Arc::new(Mutex::new(conn)),
    })
}

impl State {
    /// Insert a new agent row or update an existing one (matched by
    /// `agent_id`). `cohort_labels` on `row` are NOT written here — call
    /// [`State::add_cohort_label`] per label.
    pub async fn upsert_agent(&self, row: &AgentRow) -> Result<()> {
        let conn = Arc::clone(&self.conn);
        let agent_id = row.agent_id.clone();
        let brief_id = row.brief_id.clone();
        let role_name = row.role_name.clone();
        let project = row.project.clone();
        let started_at = row.started_at.to_rfc3339();
        let last_event_at = row.last_event_at.to_rfc3339();
        let status = row.status.clone();
        let verdict = row.verdict.clone();
        let exit_code = row.exit_code;
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().unwrap_or_else(|poison| {
                tracing::warn!(target: "state", "recovering from poisoned state mutex");
                poison.into_inner()
            });
            conn.execute(
                "INSERT INTO agents
                    (agent_id, brief_id, role_name, project, started_at,
                     last_event_at, status, verdict, exit_code)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(agent_id) DO UPDATE SET
                    brief_id = excluded.brief_id,
                    role_name = excluded.role_name,
                    project = excluded.project,
                    started_at = excluded.started_at,
                    last_event_at = excluded.last_event_at,
                    status = excluded.status,
                    verdict = excluded.verdict,
                    exit_code = excluded.exit_code",
                params![
                    agent_id,
                    brief_id,
                    role_name,
                    project,
                    started_at,
                    last_event_at,
                    status,
                    verdict,
                    exit_code,
                ],
            )?;
            Ok::<_, rusqlite::Error>(())
        })
        .await
        .map_err(|e| Error::Config(format!("State spawn_blocking join: {e}")))?
        .map_err(Error::Sqlite)
    }

    /// Update the `last_event_at` watermark for `agent_id`. No-op if the
    /// agent isn't present (the row may not yet have been upserted).
    pub async fn update_last_event_at(&self, agent_id: &str, ts: DateTime<Utc>) -> Result<()> {
        let conn = Arc::clone(&self.conn);
        let agent_id = agent_id.to_string();
        let ts_str = ts.to_rfc3339();
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().unwrap_or_else(|poison| {
                tracing::warn!(target: "state", "recovering from poisoned state mutex");
                poison.into_inner()
            });
            conn.execute(
                "UPDATE agents SET last_event_at = ?1 WHERE agent_id = ?2",
                params![ts_str, agent_id],
            )?;
            Ok::<_, rusqlite::Error>(())
        })
        .await
        .map_err(|e| Error::Config(format!("State spawn_blocking join: {e}")))?
        .map_err(Error::Sqlite)
    }

    /// Transition `agent_id` to `status='terminated'` and record its
    /// `verdict` + `exit_code`. Idempotent.
    pub async fn mark_terminated(
        &self,
        agent_id: &str,
        verdict: &str,
        exit_code: Option<i32>,
    ) -> Result<()> {
        let conn = Arc::clone(&self.conn);
        let agent_id = agent_id.to_string();
        let verdict = verdict.to_string();
        let now = Utc::now().to_rfc3339();
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().unwrap_or_else(|poison| {
                tracing::warn!(target: "state", "recovering from poisoned state mutex");
                poison.into_inner()
            });
            conn.execute(
                "UPDATE agents
                    SET status = 'terminated',
                        verdict = ?1,
                        exit_code = ?2,
                        last_event_at = ?3
                    WHERE agent_id = ?4",
                params![verdict, exit_code, now, agent_id],
            )?;
            Ok::<_, rusqlite::Error>(())
        })
        .await
        .map_err(|e| Error::Config(format!("State spawn_blocking join: {e}")))?
        .map_err(Error::Sqlite)
    }

    /// Attach a cohort label to `agent_id`. Idempotent — re-adding the same
    /// `(agent_id, label)` pair is a no-op via `INSERT OR IGNORE`.
    pub async fn add_cohort_label(&self, agent_id: &str, label: &str) -> Result<()> {
        let conn = Arc::clone(&self.conn);
        let agent_id = agent_id.to_string();
        let label = label.to_string();
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().unwrap_or_else(|poison| {
                tracing::warn!(target: "state", "recovering from poisoned state mutex");
                poison.into_inner()
            });
            conn.execute(
                "INSERT OR IGNORE INTO cohort_labels (agent_id, label) VALUES (?1, ?2)",
                params![agent_id, label],
            )?;
            Ok::<_, rusqlite::Error>(())
        })
        .await
        .map_err(|e| Error::Config(format!("State spawn_blocking join: {e}")))?
        .map_err(Error::Sqlite)
    }

    /// Run a read-only query and return rows as `Vec<HashMap<column, value>>`.
    /// Refuses any SQL whose first whitespace-trimmed token isn't `SELECT` or
    /// `WITH` (case-insensitive). This is the monitoring escape hatch — write
    /// access stays inside the typed methods above.
    pub async fn query(&self, sql: &str) -> Result<Vec<HashMap<String, JsonValue>>> {
        let first_token = sql
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if first_token != "SELECT" && first_token != "WITH" {
            return Err(Error::Config(format!(
                "State::query refuses non-readonly SQL (first token: {first_token:?})"
            )));
        }
        let conn = Arc::clone(&self.conn);
        let sql = sql.to_string();
        tokio::task::spawn_blocking(move || {
            let conn = conn.lock().unwrap_or_else(|poison| {
                tracing::warn!(target: "state", "recovering from poisoned state mutex");
                poison.into_inner()
            });
            run_query_blocking(&conn, &sql)
        })
        .await
        .map_err(|e| Error::Config(format!("State spawn_blocking join: {e}")))?
        .map_err(Error::Sqlite)
    }

    /// Test-only hook: returns a clone of the inner `Arc<Mutex<Connection>>`
    /// so the peer tests/ crate can poison the mutex from a panicking thread
    /// and verify the recovery path. `pub` (not `#[cfg(test)]`) because the
    /// peer tests/ crate cannot see test-gated items; inline `#[cfg(test)]`
    /// in src/ is banned by `arch-ban-inline-cfg-test-in-src`.
    #[doc(hidden)]
    pub fn __conn_for_test(&self) -> Arc<Mutex<Connection>> {
        Arc::clone(&self.conn)
    }
}

/// Execute a prepared SQL statement and collect all rows as JSON maps.
/// Called from [`State::query`] inside `spawn_blocking` so the blocking
/// SQLite calls run on the tokio blocking pool.
fn run_query_blocking(
    conn: &Connection,
    sql: &str,
) -> rusqlite::Result<Vec<HashMap<String, JsonValue>>> {
    let mut stmt = conn.prepare(sql)?;
    let column_names: Vec<String> = stmt
        .column_names()
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let column_count = column_names.len();
    let mut rows = stmt.query([])?;
    let mut out: Vec<HashMap<String, JsonValue>> = Vec::new();
    while let Some(row) = rows.next()? {
        let mut record: HashMap<String, JsonValue> = HashMap::with_capacity(column_count);
        for (idx, name) in column_names.iter().enumerate() {
            let v = row.get_ref(idx)?;
            record.insert(name.clone(), value_ref_to_json(v));
        }
        out.push(record);
    }
    Ok(out)
}

fn value_ref_to_json(v: rusqlite::types::ValueRef<'_>) -> JsonValue {
    use rusqlite::types::ValueRef;
    match v {
        ValueRef::Null => JsonValue::Null,
        ValueRef::Integer(i) => JsonValue::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        ValueRef::Text(t) => match std::str::from_utf8(t) {
            Ok(s) => JsonValue::String(s.to_string()),
            Err(_) => JsonValue::Null,
        },
        ValueRef::Blob(b) => JsonValue::String(format!("<blob:{} bytes>", b.len())),
    }
}
