use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use clanman_protocol::{
    AgentMessage, AgentRole, DEFAULT_CLIPROXY_PORT, HarnessKind, Orchestration, OrchestrationNode,
    OrchestrationStatus, ProviderBackend, ProviderProfile, ProxyProtocol, Session, SessionStatus,
};
use rusqlite::{Connection, params};
use std::path::Path;
use std::sync::Mutex;
use uuid::Uuid;

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).context("failed to open sqlite db")?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.migrate()?;
        store.seed_default_profiles()?;
        Ok(store)
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.migrate()?;
        store.seed_default_profiles()?;
        Ok(store)
    }

    fn migrate(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        // Additive column migrations for existing databases (errors = already present).
        let add_columns = |conn: &Connection| {
            for sql in [
                "ALTER TABLE sessions ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
                "ALTER TABLE sessions ADD COLUMN archived INTEGER NOT NULL DEFAULT 0",
                "ALTER TABLE sessions ADD COLUMN skip_permissions INTEGER",
            ] {
                let _ = conn.execute(sql, []);
            }
        };
        // Earlier builds stored Claude's cumulative `total_cost_usd` on every turn, so
        // `SUM(cost_usd)` multiplied session cost by turn count. Convert monotonically
        // non-decreasing per-session Claude cost sequences into per-turn deltas once.
        let migrate_cumulative_claude_costs = |conn: &Connection| {
            let done: Option<String> = conn
                .query_row(
                    "SELECT value FROM kv WHERE key = 'migration_claude_cost_delta_v1'",
                    [],
                    |r| r.get(0),
                )
                .ok();
            if done.is_some() {
                return;
            }
            let Ok(mut stmt) = conn.prepare(
                "SELECT id, session_id, cost_usd FROM usage_events
                 WHERE provider = 'claude' AND cost_usd > 0.0
                 ORDER BY session_id ASC, id ASC",
            ) else {
                return;
            };
            let rows: Vec<(i64, String, f64)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .ok()
                .map(|it| it.flatten().collect())
                .unwrap_or_default();
            drop(stmt);

            let mut by_session: std::collections::HashMap<String, Vec<(i64, f64)>> =
                std::collections::HashMap::new();
            for (id, sid, cost) in rows {
                by_session.entry(sid).or_default().push((id, cost));
            }
            for (sid, entries) in by_session {
                if entries.len() < 2 {
                    if let Some((_, cost)) = entries.last() {
                        let _ = conn.execute(
                            "INSERT INTO kv (key, value) VALUES (?1, ?2)
                             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                            params![format!("claude_cost_watermark:{sid}"), cost.to_string()],
                        );
                    }
                    continue;
                }
                let mut prev = 0.0f64;
                for (id, raw_cost) in &entries {
                    let delta = if *raw_cost >= prev {
                        (*raw_cost - prev).max(0.0)
                    } else {
                        *raw_cost
                    };
                    let _ = conn.execute(
                        "UPDATE usage_events SET cost_usd = ?1 WHERE id = ?2",
                        params![delta, id],
                    );
                    prev = *raw_cost;
                }
                let _ = conn.execute(
                    "INSERT INTO kv (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![format!("claude_cost_watermark:{sid}"), prev.to_string()],
                );
            }
            let _ = conn.execute(
                "INSERT INTO kv (key, value) VALUES ('migration_claude_cost_delta_v1', '1')
                 ON CONFLICT(key) DO UPDATE SET value = '1'",
                [],
            );
        };
        let result = conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA busy_timeout = 5000;
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                tmux_session TEXT NOT NULL UNIQUE,
                workspace_path TEXT NOT NULL,
                worktree_path TEXT,
                branch TEXT,
                harness TEXT NOT NULL,
                profile_id TEXT,
                model_override TEXT,
                status_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                last_activity_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT,
                backend_json TEXT NOT NULL,
                extra_env_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS orchestrations (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                goal TEXT NOT NULL,
                workspace_path TEXT NOT NULL,
                status_json TEXT NOT NULL,
                god_session_id TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS orchestration_nodes (
                session_id TEXT PRIMARY KEY,
                orchestration_id TEXT NOT NULL,
                parent_session_id TEXT,
                role TEXT NOT NULL,
                title TEXT NOT NULL,
                task_prompt TEXT NOT NULL,
                depth INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS agent_messages (
                id TEXT PRIMARY KEY,
                orchestration_id TEXT NOT NULL,
                from_session_id TEXT,
                to_session_id TEXT NOT NULL,
                content TEXT NOT NULL,
                delivered INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS kv (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS chat_turns (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id TEXT NOT NULL,
                role TEXT NOT NULL,
                title TEXT,
                content TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS session_provider_ids (
                session_id TEXT PRIMARY KEY,
                provider_session_id TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS usage_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                provider TEXT NOT NULL,
                session_id TEXT NOT NULL,
                input_tokens INTEGER NOT NULL DEFAULT 0,
                output_tokens INTEGER NOT NULL DEFAULT 0,
                cost_usd REAL NOT NULL DEFAULT 0.0,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_chat_turns_session ON chat_turns(session_id);
            CREATE INDEX IF NOT EXISTS idx_usage_events_created ON usage_events(created_at);
            CREATE INDEX IF NOT EXISTS idx_usage_events_session ON usage_events(session_id);
            CREATE INDEX IF NOT EXISTS idx_orch_nodes_orch ON orchestration_nodes(orchestration_id);
            CREATE INDEX IF NOT EXISTS idx_agent_msgs_orch ON agent_messages(orchestration_id);
            "#,
        );
        result?;
        add_columns(&conn);
        migrate_cumulative_claude_costs(&conn);
        Ok(())
    }

    fn seed_default_profiles(&self) -> Result<()> {
        if !self.list_profiles()?.is_empty() {
            return Ok(());
        }
        self.upsert_profile(&ProviderProfile {
            id: "native".into(),
            name: "Native Subscription".into(),
            description: Some("Use each harness's own native login/subscription directly.".into()),
            backend: ProviderBackend::Native,
            extra_env: Default::default(),
        })?;
        self.upsert_profile(&ProviderProfile {
            id: "cliproxy-default".into(),
            name: "CLIProxyAPI (Local :8317)".into(),
            description: Some(
                "Route requests through local CLIProxyAPI pool on http://127.0.0.1:8317.".into(),
            ),
            backend: ProviderBackend::CliProxy {
                base_url: format!("http://127.0.0.1:{DEFAULT_CLIPROXY_PORT}"),
                api_key: "clanman-local-key".into(),
                default_model: None,
                protocol: ProxyProtocol::Auto,
            },
            extra_env: Default::default(),
        })?;
        Ok(())
    }

    pub fn get_kv(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| {
            r.get(0)
        })
        .ok()
    }

    pub fn set_kv(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_kv(&self, key: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM kv WHERE key = ?1", params![key])?;
        Ok(())
    }

    pub fn get_or_create_host_id(&self) -> Result<String> {
        let conn = self.conn.lock().unwrap();
        let existing: Option<String> = conn
            .query_row("SELECT value FROM kv WHERE key = 'host_id'", [], |r| {
                r.get(0)
            })
            .ok();
        if let Some(id) = existing {
            return Ok(id);
        }
        let id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO kv (key, value) VALUES ('host_id', ?1)",
            params![id],
        )?;
        Ok(id)
    }

    // ---- Sessions ----

    pub fn upsert_session(&self, s: &Session) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO sessions (
                id, name, tmux_session, workspace_path, worktree_path, branch,
                harness, profile_id, model_override, status_json, created_at, last_activity_at,
                pinned, archived, skip_permissions
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                worktree_path = excluded.worktree_path,
                branch = excluded.branch,
                harness = excluded.harness,
                pinned = excluded.pinned,
                archived = excluded.archived,
                skip_permissions = excluded.skip_permissions,
                profile_id = excluded.profile_id,
                model_override = excluded.model_override,
                status_json = excluded.status_json,
                last_activity_at = excluded.last_activity_at
            "#,
            params![
                s.id.to_string(),
                s.name,
                s.tmux_session,
                s.workspace_path,
                s.worktree_path,
                s.branch,
                serde_json::to_string(&s.harness)?,
                s.profile_id,
                s.model_override,
                serde_json::to_string(&s.status)?,
                s.created_at.to_rfc3339(),
                s.last_activity_at.to_rfc3339(),
                s.pinned,
                s.archived,
                s.skip_permissions,
            ],
        )?;
        Ok(())
    }

    pub fn update_session_status(
        &self,
        id: Uuid,
        status: &SessionStatus,
    ) -> Result<Option<Session>> {
        let changed = self.conn.lock().unwrap().execute(
            "UPDATE sessions SET status_json = ?2, last_activity_at = ?3 WHERE id = ?1",
            params![
                id.to_string(),
                serde_json::to_string(status)?,
                chrono::Utc::now().to_rfc3339()
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        self.get_session(id)
    }

    fn row_to_session(r: &rusqlite::Row<'_>) -> rusqlite::Result<Session> {
        let id: String = r.get(0)?;
        let harness_json: String = r.get(6)?;
        let status_json: String = r.get(9)?;
        let created_at: String = r.get(10)?;
        let last_activity_at: String = r.get(11)?;
        Ok(Session {
            id: Uuid::parse_str(&id).unwrap_or_else(|_| Uuid::new_v4()),
            name: r.get(1)?,
            tmux_session: r.get(2)?,
            workspace_path: r.get(3)?,
            worktree_path: r.get(4)?,
            branch: r.get(5)?,
            harness: serde_json::from_str(&harness_json).unwrap_or(HarnessKind::Claude),
            profile_id: r.get(7)?,
            model_override: r.get(8)?,
            status: serde_json::from_str(&status_json).unwrap_or(SessionStatus::Idle),
            created_at: DateTime::parse_from_rfc3339(&created_at)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            last_activity_at: DateTime::parse_from_rfc3339(&last_activity_at)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            pinned: r.get(12)?,
            archived: r.get(13)?,
            skip_permissions: r.get(14)?,
        })
    }

    pub fn list_sessions(&self) -> Result<Vec<Session>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, tmux_session, workspace_path, worktree_path, branch, harness, profile_id, model_override, status_json, created_at, last_activity_at, pinned, archived, skip_permissions
             FROM sessions ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], Self::row_to_session)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_session(&self, id: Uuid) -> Result<Option<Session>> {
        let conn = self.conn.lock().unwrap();
        match conn.query_row(
            "SELECT id, name, tmux_session, workspace_path, worktree_path, branch, harness, profile_id, model_override, status_json, created_at, last_activity_at, pinned, archived, skip_permissions
             FROM sessions WHERE id = ?1",
            params![id.to_string()],
            Self::row_to_session,
        ) {
            Ok(s) => Ok(Some(s)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn delete_session(&self, id: Uuid) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let id_str = id.to_string();
        tx.execute("DELETE FROM sessions WHERE id = ?1", params![id_str])?;
        tx.execute(
            "DELETE FROM orchestration_nodes WHERE session_id = ?1",
            params![id_str],
        )?;
        tx.execute(
            "DELETE FROM agent_messages WHERE from_session_id = ?1 OR to_session_id = ?1",
            params![id_str],
        )?;
        tx.execute(
            "DELETE FROM chat_turns WHERE session_id = ?1",
            params![id_str],
        )?;
        tx.execute(
            "DELETE FROM session_provider_ids WHERE session_id = ?1",
            params![id_str],
        )?;
        tx.execute(
            "DELETE FROM kv WHERE key = ?1",
            params![format!("claude_cost_watermark:{id}")],
        )?;
        tx.commit()?;
        Ok(())
    }

    // ---- Structured Chat Turns ----

    pub fn append_chat_turn(
        &self,
        session_id: Uuid,
        role: clanman_protocol::ChatRole,
        title: Option<&str>,
        content: &str,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO chat_turns (session_id, role, title, content, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                session_id.to_string(),
                serde_json::to_string(&role)?,
                title,
                content,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn list_chat_turns(&self, session_id: Uuid) -> Result<Vec<clanman_protocol::ChatTurn>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT role, title, content FROM chat_turns WHERE session_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![session_id.to_string()], |r| {
            let role_json: String = r.get(0)?;
            Ok(clanman_protocol::ChatTurn {
                role: serde_json::from_str(&role_json)
                    .unwrap_or(clanman_protocol::ChatRole::Assistant),
                title: r.get(1)?,
                content: r.get(2)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_provider_session_id(&self, session_id: Uuid) -> Option<String> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT provider_session_id FROM session_provider_ids WHERE session_id = ?1",
            params![session_id.to_string()],
            |r| r.get(0),
        )
        .ok()
    }

    pub fn set_provider_session_id(&self, session_id: Uuid, provider_id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO session_provider_ids (session_id, provider_session_id) VALUES (?1, ?2)
             ON CONFLICT(session_id) DO UPDATE SET provider_session_id = excluded.provider_session_id",
            params![session_id.to_string(), provider_id],
        )?;
        Ok(())
    }

    /// Forget the agent conversation id (next chat turn starts a new conversation).
    pub fn clear_provider_session_id(&self, session_id: Uuid) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM session_provider_ids WHERE session_id = ?1",
            params![session_id.to_string()],
        )?;
        Ok(())
    }

    /// All provider conversation/thread IDs currently bound to sessions other than `exclude_session`.
    pub fn list_other_provider_session_ids(
        &self,
        exclude_session: Uuid,
    ) -> std::collections::HashSet<String> {
        let conn = self.conn.lock().unwrap();
        let Ok(mut stmt) = conn
            .prepare("SELECT provider_session_id FROM session_provider_ids WHERE session_id != ?1")
        else {
            return Default::default();
        };
        let Ok(rows) = stmt.query_map(params![exclude_session.to_string()], |r| {
            r.get::<_, String>(0)
        }) else {
            return Default::default();
        };
        rows.flatten().collect()
    }

    // ---- Usage Tracking ----

    pub fn record_usage(
        &self,
        provider: &str,
        session_id: Uuid,
        input_tokens: u64,
        output_tokens: u64,
        cost_usd: f64,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO usage_events (provider, session_id, input_tokens, output_tokens, cost_usd, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                provider,
                session_id.to_string(),
                input_tokens as i64,
                output_tokens as i64,
                cost_usd,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    /// Convert a cumulative session cost reported by Claude (`total_cost_usd`) into
    /// a per-turn incremental delta so `SUM(cost_usd)` never double-counts resumed turns.
    pub fn claude_cost_delta(&self, session_id: Uuid, cumulative_cost_usd: f64) -> f64 {
        if cumulative_cost_usd <= 0.0 {
            return 0.0;
        }
        let key = format!("claude_cost_watermark:{session_id}");
        let conn = self.conn.lock().unwrap();
        let prev = conn
            .query_row("SELECT value FROM kv WHERE key = ?1", params![&key], |r| {
                r.get::<_, String>(0)
            })
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let delta = if cumulative_cost_usd >= prev {
            (cumulative_cost_usd - prev).max(0.0)
        } else {
            cumulative_cost_usd
        };
        let _ = conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![&key, cumulative_cost_usd.to_string()],
        );
        delta
    }

    pub fn usage_totals_by_provider_since(
        &self,
        since: DateTime<Utc>,
    ) -> Result<std::collections::HashMap<String, (u64, u64, u64, f64)>> {
        let conn = self.conn.lock().unwrap();
        let cutoff = since.to_rfc3339();
        let mut stmt = conn.prepare(
            "SELECT provider, COUNT(*), COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0), COALESCE(SUM(cost_usd), 0.0)
             FROM usage_events WHERE created_at >= ?1 GROUP BY provider",
        )?;
        let mut map = std::collections::HashMap::new();
        let rows = stmt.query_map(params![cutoff], |r| {
            let p: String = r.get(0)?;
            let turns: i64 = r.get(1)?;
            let inp: i64 = r.get(2)?;
            let out: i64 = r.get(3)?;
            let cost: f64 = r.get(4)?;
            Ok((
                p,
                (
                    turns.max(0) as u64,
                    inp.max(0) as u64,
                    out.max(0) as u64,
                    cost,
                ),
            ))
        })?;
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn usage_totals_by_profile_since(
        &self,
        profile_id: &str,
        since: DateTime<Utc>,
    ) -> Result<(u64, u64, u64, f64)> {
        let conn = self.conn.lock().unwrap();
        let cutoff = since.to_rfc3339();
        let row = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(u.input_tokens), 0), COALESCE(SUM(u.output_tokens), 0), COALESCE(SUM(u.cost_usd), 0.0)
             FROM usage_events u
             INNER JOIN sessions s ON s.id = u.session_id
             WHERE s.profile_id = ?1 AND u.created_at >= ?2",
            params![profile_id, cutoff],
            |r| {
                let turns: i64 = r.get(0)?;
                let inp: i64 = r.get(1)?;
                let out: i64 = r.get(2)?;
                let cost: f64 = r.get(3)?;
                Ok((
                    turns.max(0) as u64,
                    inp.max(0) as u64,
                    out.max(0) as u64,
                    cost,
                ))
            },
        )?;
        Ok(row)
    }

    // ---- Profiles ----

    pub fn upsert_profile(&self, p: &ProviderProfile) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO profiles (id, name, description, backend_json, extra_env_json)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                description = excluded.description,
                backend_json = excluded.backend_json,
                extra_env_json = excluded.extra_env_json
            "#,
            params![
                p.id,
                p.name,
                p.description,
                serde_json::to_string(&p.backend)?,
                serde_json::to_string(&p.extra_env)?,
            ],
        )?;
        Ok(())
    }

    pub fn list_profiles(&self) -> Result<Vec<ProviderProfile>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, description, backend_json, extra_env_json FROM profiles ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let backend_json: String = r.get(3)?;
            let extra_env_json: String = r.get(4)?;
            Ok(ProviderProfile {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                backend: serde_json::from_str(&backend_json).unwrap_or(ProviderBackend::Native),
                extra_env: serde_json::from_str(&extra_env_json).unwrap_or_default(),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_profile(&self, id: &str) -> Result<Option<ProviderProfile>> {
        let conn = self.conn.lock().unwrap();
        match conn.query_row(
            "SELECT id, name, description, backend_json, extra_env_json FROM profiles WHERE id = ?1",
            params![id],
            |r| {
                let backend_json: String = r.get(3)?;
                let extra_env_json: String = r.get(4)?;
                Ok(ProviderProfile {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    backend: serde_json::from_str(&backend_json).unwrap_or(ProviderBackend::Native),
                    extra_env: serde_json::from_str(&extra_env_json).unwrap_or_default(),
                })
            },
        ) {
            Ok(p) => Ok(Some(p)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn delete_profile(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM profiles WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---- Orchestrations ----

    pub fn upsert_orchestration(&self, orch: &Orchestration) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO orchestrations (id, name, goal, workspace_path, status_json, god_session_id, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                goal = excluded.goal,
                status_json = excluded.status_json,
                updated_at = excluded.updated_at
            "#,
            params![
                orch.id.to_string(),
                orch.name,
                orch.goal,
                orch.workspace_path,
                serde_json::to_string(&orch.status)?,
                orch.god_session_id.to_string(),
                orch.created_at.to_rfc3339(),
                orch.updated_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn list_orchestrations(&self) -> Result<Vec<Orchestration>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, goal, workspace_path, status_json, god_session_id, created_at, updated_at
             FROM orchestrations ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            let status_json: String = r.get(4)?;
            let god_id: String = r.get(5)?;
            let created_at: String = r.get(6)?;
            let updated_at: String = r.get(7)?;
            Ok(Orchestration {
                id: Uuid::parse_str(&id).unwrap_or_else(|_| Uuid::new_v4()),
                name: r.get(1)?,
                goal: r.get(2)?,
                workspace_path: r.get(3)?,
                status: serde_json::from_str(&status_json).unwrap_or(OrchestrationStatus::Active),
                god_session_id: Uuid::parse_str(&god_id).unwrap_or_else(|_| Uuid::new_v4()),
                created_at: DateTime::parse_from_rfc3339(&created_at)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
                updated_at: DateTime::parse_from_rfc3339(&updated_at)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_orchestration(&self, id: Uuid) -> Result<Option<Orchestration>> {
        let conn = self.conn.lock().unwrap();
        match conn.query_row(
            "SELECT id, name, goal, workspace_path, status_json, god_session_id, created_at, updated_at
             FROM orchestrations WHERE id = ?1",
            params![id.to_string()],
            |r| {
                let id: String = r.get(0)?;
                let status_json: String = r.get(4)?;
                let god_id: String = r.get(5)?;
                let created_at: String = r.get(6)?;
                let updated_at: String = r.get(7)?;
                Ok(Orchestration {
                    id: Uuid::parse_str(&id).unwrap_or_else(|_| Uuid::new_v4()),
                    name: r.get(1)?,
                    goal: r.get(2)?,
                    workspace_path: r.get(3)?,
                    status: serde_json::from_str(&status_json)
                        .unwrap_or(OrchestrationStatus::Active),
                    god_session_id: Uuid::parse_str(&god_id).unwrap_or_else(|_| Uuid::new_v4()),
                    created_at: DateTime::parse_from_rfc3339(&created_at)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                    updated_at: DateTime::parse_from_rfc3339(&updated_at)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                })
            },
        ) {
            Ok(o) => Ok(Some(o)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn insert_orchestration_node(&self, node: &OrchestrationNode) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO orchestration_nodes (
                session_id, orchestration_id, parent_session_id, role, title, task_prompt, depth, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
            params![
                node.session_id.to_string(),
                node.orchestration_id.to_string(),
                node.parent_session_id.map(|u| u.to_string()),
                serde_json::to_string(&node.role)?,
                node.title,
                node.task_prompt,
                node.depth as i64,
                node.created_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn list_orchestration_nodes(&self, orch_id: Uuid) -> Result<Vec<OrchestrationNode>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT session_id, orchestration_id, parent_session_id, role, title, task_prompt, depth, created_at
             FROM orchestration_nodes WHERE orchestration_id = ?1 ORDER BY depth ASC, created_at ASC",
        )?;
        let rows = stmt.query_map(params![orch_id.to_string()], |r| {
            let sid: String = r.get(0)?;
            let oid: String = r.get(1)?;
            let pid: Option<String> = r.get(2)?;
            let role_json: String = r.get(3)?;
            let depth: i64 = r.get(6)?;
            let created_at: String = r.get(7)?;
            Ok(OrchestrationNode {
                session_id: Uuid::parse_str(&sid).unwrap_or_else(|_| Uuid::new_v4()),
                orchestration_id: Uuid::parse_str(&oid).unwrap_or_else(|_| Uuid::new_v4()),
                parent_session_id: pid.and_then(|p| Uuid::parse_str(&p).ok()),
                role: serde_json::from_str(&role_json).unwrap_or(AgentRole::Agent),
                title: r.get(4)?,
                task_prompt: r.get(5)?,
                depth: depth.max(0) as u32,
                created_at: DateTime::parse_from_rfc3339(&created_at)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn insert_agent_message(&self, msg: &AgentMessage) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO agent_messages (id, orchestration_id, from_session_id, to_session_id, content, delivered, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            "#,
            params![
                msg.id.to_string(),
                msg.orchestration_id.to_string(),
                msg.from_session_id.map(|u| u.to_string()),
                msg.to_session_id.to_string(),
                msg.content,
                if msg.delivered { 1 } else { 0 },
                msg.created_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn list_agent_messages(&self, orch_id: Uuid, limit: usize) -> Result<Vec<AgentMessage>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, orchestration_id, from_session_id, to_session_id, content, delivered, created_at
             FROM agent_messages WHERE orchestration_id = ?1 ORDER BY created_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![orch_id.to_string(), limit as i64], |r| {
            let id: String = r.get(0)?;
            let oid: String = r.get(1)?;
            let from_id: Option<String> = r.get(2)?;
            let to_id: String = r.get(3)?;
            let delivered: i64 = r.get(5)?;
            let created_at: String = r.get(6)?;
            Ok(AgentMessage {
                id: Uuid::parse_str(&id).unwrap_or_else(|_| Uuid::new_v4()),
                orchestration_id: Uuid::parse_str(&oid).unwrap_or_else(|_| Uuid::new_v4()),
                from_session_id: from_id.and_then(|s| Uuid::parse_str(&s).ok()),
                to_session_id: Uuid::parse_str(&to_id).unwrap_or_else(|_| Uuid::new_v4()),
                content: r.get(4)?,
                delivered: delivered != 0,
                created_at: DateTime::parse_from_rfc3339(&created_at)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out.reverse();
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_cost_delta_avoids_cumulative_double_counting() {
        let store = Store::open_in_memory().unwrap();
        let sid = Uuid::new_v4();
        assert!((store.claude_cost_delta(sid, 10.0) - 10.0).abs() < 1e-9);
        assert!((store.claude_cost_delta(sid, 10.25) - 0.25).abs() < 1e-9);
        assert!((store.claude_cost_delta(sid, 11.00) - 0.75).abs() < 1e-9);
        // Reset (new underlying session) records full value again.
        assert!((store.claude_cost_delta(sid, 2.00) - 2.00).abs() < 1e-9);
    }
}
