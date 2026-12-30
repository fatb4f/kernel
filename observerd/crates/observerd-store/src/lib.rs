//! SQLite WAL + FTS5 local ledger (`events`, `shadow_soak`, `lessons`)
//! with idempotency keys, `trace_id` correlation, and defense-in-depth
//! rejection of any `agy.synthetic.hypothesis == true` telemetry event.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use chrono::Utc;
use observerd_redact::{QUARANTINE_DROP_ATTR, TelemetryEvent};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Errors returned by `observerd-store`.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error(
        "defense-in-depth quarantine violation: synthetic hypothesis event (trace_id={0}) rejected from store"
    )]
    SyntheticQuarantineViolation(String),
    #[error("idempotency_key is required and cannot be empty")]
    MissingIdempotencyKey,
    #[error("trace_id is required and cannot be empty")]
    MissingTraceId,
}

/// Result of an idempotent insert into SQLite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertStatus {
    Inserted,
    DuplicateIgnored,
}

/// Persisted telemetry event record retrieved from `events`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StoredEvent {
    pub id: i64,
    pub idempotency_key: String,
    pub trace_id: String,
    pub span_id: Option<String>,
    pub name: String,
    pub source: String,
    pub timestamp: String,
    pub attributes: BTreeMap<String, Value>,
    pub created_at: String,
}

/// Persisted `#ShadowPromotionGate` soak record in `shadow_soak`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ShadowSoakRecord {
    pub rule_id: String,
    pub min_soak_samples: u64,
    pub observed_samples: u64,
    pub fp_count: u64,
    pub hypotheses_run: u64,
    pub hypotheses_matched: u64,
    pub synthetic_leaked_to_prod: u64,
    pub updated_at: String,
}

/// Persisted Horon-style learned lesson record in `lessons`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LessonRecord {
    pub idempotency_key: String,
    pub trace_id: String,
    pub rule_id: String,
    pub summary: String,
    pub metadata: Value,
    pub created_at: String,
}

/// SQLite WAL + FTS5 local ledger.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Open or create a file-backed SQLite WAL + FTS5 ledger at `path`.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Open an in-memory SQLite ledger (primarily for tests).
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                idempotency_key TEXT NOT NULL UNIQUE,
                trace_id TEXT NOT NULL,
                span_id TEXT,
                name TEXT NOT NULL,
                source TEXT NOT NULL,
                timestamp TEXT NOT NULL,
                attributes_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_events_trace_id ON events(trace_id);
            CREATE INDEX IF NOT EXISTS idx_events_source ON events(source);
            CREATE INDEX IF NOT EXISTS idx_events_timestamp ON events(timestamp);

            CREATE VIRTUAL TABLE IF NOT EXISTS events_fts USING fts5(
                name,
                source,
                attributes_json,
                content='events',
                content_rowid='id'
            );

            CREATE TRIGGER IF NOT EXISTS events_ai AFTER INSERT ON events BEGIN
                INSERT INTO events_fts(rowid, name, source, attributes_json)
                VALUES (new.id, new.name, new.source, new.attributes_json);
            END;

            CREATE TRIGGER IF NOT EXISTS events_ad AFTER DELETE ON events BEGIN
                INSERT INTO events_fts(events_fts, rowid, name, source, attributes_json)
                VALUES ('delete', old.id, old.name, old.source, old.attributes_json);
            END;

            CREATE TRIGGER IF NOT EXISTS events_au AFTER UPDATE ON events BEGIN
                INSERT INTO events_fts(events_fts, rowid, name, source, attributes_json)
                VALUES ('delete', old.id, old.name, old.source, old.attributes_json);
                INSERT INTO events_fts(rowid, name, source, attributes_json)
                VALUES (new.id, new.name, new.source, new.attributes_json);
            END;

            CREATE TABLE IF NOT EXISTS shadow_soak (
                rule_id TEXT PRIMARY KEY,
                min_soak_samples INTEGER NOT NULL DEFAULT 100,
                observed_samples INTEGER NOT NULL DEFAULT 0,
                fp_count INTEGER NOT NULL DEFAULT 0,
                hypotheses_run INTEGER NOT NULL DEFAULT 0,
                hypotheses_matched INTEGER NOT NULL DEFAULT 0,
                synthetic_leaked_to_prod INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS lessons (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                idempotency_key TEXT NOT NULL UNIQUE,
                trace_id TEXT NOT NULL,
                rule_id TEXT NOT NULL,
                summary TEXT NOT NULL,
                metadata_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_lessons_trace_id ON lessons(trace_id);
            CREATE INDEX IF NOT EXISTS idx_lessons_rule_id ON lessons(rule_id);

            CREATE VIRTUAL TABLE IF NOT EXISTS lessons_fts USING fts5(
                rule_id,
                summary,
                metadata_json,
                content='lessons',
                content_rowid='id'
            );

            CREATE TRIGGER IF NOT EXISTS lessons_ai AFTER INSERT ON lessons BEGIN
                INSERT INTO lessons_fts(rowid, rule_id, summary, metadata_json)
                VALUES (new.id, new.rule_id, new.summary, new.metadata_json);
            END;

            CREATE TRIGGER IF NOT EXISTS lessons_ad AFTER DELETE ON lessons BEGIN
                INSERT INTO lessons_fts(lessons_fts, rowid, rule_id, summary, metadata_json)
                VALUES ('delete', old.id, old.rule_id, old.summary, old.metadata_json);
            END;
            "#,
        )?;
        Ok(Self { conn })
    }

    /// Return the active SQLite journal mode (e.g. `"wal"` on file-backed DBs).
    pub fn journal_mode(&self) -> Result<String, StoreError> {
        let mode: String = self
            .conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))?;
        Ok(mode)
    }

    /// Insert a redacted, non-synthetic telemetry event idempotently.
    ///
    /// **Defense-in-depth:** Rejects any event marked `agy.synthetic.hypothesis == true`
    /// even if a caller bypassed `observerd-redact`.
    pub fn insert_event(&self, event: &TelemetryEvent) -> Result<InsertStatus, StoreError> {
        if event.is_synthetic_hypothesis() {
            return Err(StoreError::SyntheticQuarantineViolation(
                event.trace_id.clone(),
            ));
        }
        if event.idempotency_key.trim().is_empty() {
            return Err(StoreError::MissingIdempotencyKey);
        }
        if event.trace_id.trim().is_empty() {
            return Err(StoreError::MissingTraceId);
        }

        let attrs_json = serde_json::to_string(&event.attributes)?;
        let created_at = Utc::now().to_rfc3339();
        let rows = self.conn.execute(
            r#"
            INSERT OR IGNORE INTO events (
                idempotency_key, trace_id, span_id, name, source, timestamp, attributes_json, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
            params![
                event.idempotency_key,
                event.trace_id,
                event.span_id,
                event.name,
                event.source,
                event.timestamp,
                attrs_json,
                created_at,
            ],
        )?;

        if rows == 0 {
            Ok(InsertStatus::DuplicateIgnored)
        } else {
            Ok(InsertStatus::Inserted)
        }
    }

    /// Count total persisted events.
    pub fn count_events(&self) -> Result<u64, StoreError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// Audit persisted `events` for any leaked `agy.synthetic.hypothesis` markers.
    /// Must always equal `0` under the quarantine invariant.
    pub fn count_synthetic_leaks(&self) -> Result<u64, StoreError> {
        let pattern = format!("%\"{QUARANTINE_DROP_ATTR}\":true%");
        let str_pattern = format!("%\"{QUARANTINE_DROP_ATTR}\":\"true\"%");
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM events WHERE attributes_json LIKE ?1 OR attributes_json LIKE ?2",
            params![pattern, str_pattern],
            |row| row.get(0),
        )?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// Query events correlated by `trace_id`.
    pub fn query_by_trace_id(&self, trace_id: &str) -> Result<Vec<StoredEvent>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT id, idempotency_key, trace_id, span_id, name, source, timestamp, attributes_json, created_at
            FROM events
            WHERE trace_id = ?1
            ORDER BY id ASC
            "#,
        )?;
        let rows = stmt.query_map(params![trace_id], map_stored_event)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Fetch the most recent `limit` events (newest first).
    pub fn recent_events(&self, limit: usize) -> Result<Vec<StoredEvent>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT id, idempotency_key, trace_id, span_id, name, source, timestamp, attributes_json, created_at
            FROM events
            ORDER BY id DESC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt.query_map(
            params![i64::try_from(limit).unwrap_or(200)],
            map_stored_event,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Full-text search across `events` via SQLite FTS5.
    pub fn search_events_fts(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<StoredEvent>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT e.id, e.idempotency_key, e.trace_id, e.span_id, e.name, e.source, e.timestamp, e.attributes_json, e.created_at
            FROM events_fts f
            JOIN events e ON e.id = f.rowid
            WHERE events_fts MATCH ?1
            ORDER BY e.id DESC
            LIMIT ?2
            "#,
        )?;
        let rows = stmt.query_map(
            params![query, i64::try_from(limit).unwrap_or(50)],
            map_stored_event,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Upsert `#ShadowPromotionGate` soak counters into `shadow_soak`.
    pub fn upsert_shadow_soak(&self, rec: &ShadowSoakRecord) -> Result<(), StoreError> {
        self.conn.execute(
            r#"
            INSERT INTO shadow_soak (
                rule_id, min_soak_samples, observed_samples, fp_count,
                hypotheses_run, hypotheses_matched, synthetic_leaked_to_prod, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(rule_id) DO UPDATE SET
                min_soak_samples = excluded.min_soak_samples,
                observed_samples = excluded.observed_samples,
                fp_count = excluded.fp_count,
                hypotheses_run = excluded.hypotheses_run,
                hypotheses_matched = excluded.hypotheses_matched,
                synthetic_leaked_to_prod = excluded.synthetic_leaked_to_prod,
                updated_at = excluded.updated_at
            "#,
            params![
                rec.rule_id,
                i64::try_from(rec.min_soak_samples).unwrap_or(100),
                i64::try_from(rec.observed_samples).unwrap_or(0),
                i64::try_from(rec.fp_count).unwrap_or(0),
                i64::try_from(rec.hypotheses_run).unwrap_or(0),
                i64::try_from(rec.hypotheses_matched).unwrap_or(0),
                i64::try_from(rec.synthetic_leaked_to_prod).unwrap_or(0),
                rec.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Fetch a single `shadow_soak` record by `rule_id`.
    pub fn get_shadow_soak(&self, rule_id: &str) -> Result<Option<ShadowSoakRecord>, StoreError> {
        self.conn
            .query_row(
                r#"
                SELECT rule_id, min_soak_samples, observed_samples, fp_count,
                       hypotheses_run, hypotheses_matched, synthetic_leaked_to_prod, updated_at
                FROM shadow_soak
                WHERE rule_id = ?1
                "#,
                params![rule_id],
                map_shadow_soak,
            )
            .optional()
            .map_err(StoreError::from)
    }

    /// List all `shadow_soak` records ordered by `rule_id`.
    pub fn list_shadow_soak(&self) -> Result<Vec<ShadowSoakRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT rule_id, min_soak_samples, observed_samples, fp_count,
                   hypotheses_run, hypotheses_matched, synthetic_leaked_to_prod, updated_at
            FROM shadow_soak
            ORDER BY rule_id ASC
            "#,
        )?;
        let rows = stmt.query_map([], map_shadow_soak)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Insert a learned lesson idempotently with `trace_id` correlation.
    pub fn insert_lesson(&self, lesson: &LessonRecord) -> Result<InsertStatus, StoreError> {
        if lesson.idempotency_key.trim().is_empty() {
            return Err(StoreError::MissingIdempotencyKey);
        }
        if lesson.trace_id.trim().is_empty() {
            return Err(StoreError::MissingTraceId);
        }
        let metadata_json = serde_json::to_string(&lesson.metadata)?;
        let rows = self.conn.execute(
            r#"
            INSERT OR IGNORE INTO lessons (
                idempotency_key, trace_id, rule_id, summary, metadata_json, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            "#,
            params![
                lesson.idempotency_key,
                lesson.trace_id,
                lesson.rule_id,
                lesson.summary,
                metadata_json,
                lesson.created_at,
            ],
        )?;
        if rows == 0 {
            Ok(InsertStatus::DuplicateIgnored)
        } else {
            Ok(InsertStatus::Inserted)
        }
    }

    /// Full-text search across `lessons` via SQLite FTS5.
    pub fn search_lessons_fts(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<LessonRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT l.idempotency_key, l.trace_id, l.rule_id, l.summary, l.metadata_json, l.created_at
            FROM lessons_fts f
            JOIN lessons l ON l.id = f.rowid
            WHERE lessons_fts MATCH ?1
            ORDER BY l.id DESC
            LIMIT ?2
            "#,
        )?;
        let rows = stmt.query_map(params![query, i64::try_from(limit).unwrap_or(50)], |row| {
            let meta_str: String = row.get(4)?;
            let metadata = serde_json::from_str(&meta_str).unwrap_or(Value::Null);
            Ok(LessonRecord {
                idempotency_key: row.get(0)?,
                trace_id: row.get(1)?,
                rule_id: row.get(2)?,
                summary: row.get(3)?,
                metadata,
                created_at: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Fetch recent lessons (newest first).
    pub fn recent_lessons(&self, limit: usize) -> Result<Vec<LessonRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT idempotency_key, trace_id, rule_id, summary, metadata_json, created_at
            FROM lessons
            ORDER BY id DESC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt.query_map(params![i64::try_from(limit).unwrap_or(50)], |row| {
            let meta_str: String = row.get(4)?;
            let metadata = serde_json::from_str(&meta_str).unwrap_or(Value::Null);
            Ok(LessonRecord {
                idempotency_key: row.get(0)?,
                trace_id: row.get(1)?,
                rule_id: row.get(2)?,
                summary: row.get(3)?,
                metadata,
                created_at: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

fn map_stored_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredEvent> {
    let attrs_str: String = row.get(7)?;
    let attributes: BTreeMap<String, Value> = serde_json::from_str(&attrs_str).unwrap_or_default();
    Ok(StoredEvent {
        id: row.get(0)?,
        idempotency_key: row.get(1)?,
        trace_id: row.get(2)?,
        span_id: row.get(3)?,
        name: row.get(4)?,
        source: row.get(5)?,
        timestamp: row.get(6)?,
        attributes,
        created_at: row.get(8)?,
    })
}

fn map_shadow_soak(row: &rusqlite::Row<'_>) -> rusqlite::Result<ShadowSoakRecord> {
    Ok(ShadowSoakRecord {
        rule_id: row.get(0)?,
        min_soak_samples: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(100),
        observed_samples: u64::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
        fp_count: u64::try_from(row.get::<_, i64>(3)?).unwrap_or(0),
        hypotheses_run: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
        hypotheses_matched: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
        synthetic_leaked_to_prod: u64::try_from(row.get::<_, i64>(6)?).unwrap_or(0),
        updated_at: row.get(7)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn wal_mode_idempotency_fts5_and_quarantine_rejection() {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("observerd.sqlite3");
        let store = Store::open(&db_path).expect("open store");
        assert_eq!(store.journal_mode().unwrap().to_ascii_lowercase(), "wal");

        // Defense-in-depth rejects synthetic hypothesis events
        let syn = TelemetryEvent::new("synthetic.probe", "weaver.synthetic_emitter", "trace-syn")
            .with_attr(QUARANTINE_DROP_ATTR, json!(true));
        assert!(matches!(
            store.insert_event(&syn),
            Err(StoreError::SyntheticQuarantineViolation(_))
        ));
        assert_eq!(store.count_events().unwrap(), 0);
        assert_eq!(store.count_synthetic_leaks().unwrap(), 0);

        // Idempotent normal insert + FTS5 search
        let ev = TelemetryEvent::new("agy.tool.exec", "agy.server", "trace-123")
            .with_idempotency_key("idem-001")
            .with_attr("tool.name", json!("cargo_test"));
        assert_eq!(store.insert_event(&ev).unwrap(), InsertStatus::Inserted);
        assert_eq!(
            store.insert_event(&ev).unwrap(),
            InsertStatus::DuplicateIgnored
        );
        assert_eq!(store.count_events().unwrap(), 1);
        assert_eq!(store.query_by_trace_id("trace-123").unwrap().len(), 1);
        assert_eq!(store.search_events_fts("cargo_test", 10).unwrap().len(), 1);

        // Shadow soak upsert
        store
            .upsert_shadow_soak(&ShadowSoakRecord {
                rule_id: "host.context.compaction_drift".to_string(),
                min_soak_samples: 100,
                observed_samples: 120,
                fp_count: 0,
                hypotheses_run: 2,
                hypotheses_matched: 2,
                synthetic_leaked_to_prod: 0,
                updated_at: Utc::now().to_rfc3339(),
            })
            .unwrap();
        let soak = store
            .get_shadow_soak("host.context.compaction_drift")
            .unwrap()
            .expect("exists");
        assert_eq!(soak.observed_samples, 120);

        // Lessons + FTS5
        let lesson = LessonRecord {
            idempotency_key: "lesson-1".to_string(),
            trace_id: "trace-123".to_string(),
            rule_id: "host.worker.max_turns".to_string(),
            summary: "Rotated worker before compaction cliff".to_string(),
            metadata: json!({"turns": 24}),
            created_at: Utc::now().to_rfc3339(),
        };
        assert_eq!(
            store.insert_lesson(&lesson).unwrap(),
            InsertStatus::Inserted
        );
        assert_eq!(store.search_lessons_fts("compaction", 10).unwrap().len(), 1);
    }
}
