//! Append-only SQLite log of `SecurityEvent`s, with keyset-paged history for `get_audit_history`.
//!
//! Callers must redact `message` and `details` before `append`. This crate stores events as given.
//! Append-only is enforced by triggers that reject UPDATE and DELETE on normal connections. They do not
//! stop anyone who can edit or replace the database file.

use std::fmt;
use std::path::Path;

use rusqlite::{Connection, params};
use sentinel_types::{
    ErrorCode, GetAuditHistoryRequest, GetAuditHistoryResponse, ReportScope, SecurityEvent,
};

pub mod events;
mod report;

pub use report::{build_report, export_report, render_markdown};

const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 200;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS events (
    id TEXT PRIMARY KEY NOT NULL,
    occurred_at TEXT NOT NULL,
    category TEXT NOT NULL,
    session_id TEXT,
    json TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_by_time ON events (occurred_at, id);
CREATE INDEX IF NOT EXISTS events_by_session ON events (session_id, occurred_at, id);
CREATE TRIGGER IF NOT EXISTS events_no_update BEFORE UPDATE ON events
BEGIN SELECT RAISE(ABORT, 'audit events are append-only'); END;
CREATE TRIGGER IF NOT EXISTS events_no_delete BEFORE DELETE ON events
BEGIN SELECT RAISE(ABORT, 'audit events are append-only'); END;
-- `INSERT OR REPLACE` deletes the old row without firing the delete trigger unless
-- recursive_triggers is on, which is per connection. Refuse any insert that reuses an id.
CREATE TRIGGER IF NOT EXISTS events_no_replace BEFORE INSERT ON events
WHEN EXISTS (SELECT 1 FROM events WHERE id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'audit events are append-only'); END;
";

#[derive(Debug)]
pub enum AuditError {
    /// Request rejected before any read: bad limit, cursor, or time bound. Maps to `invalid_argument`.
    InvalidRequest(&'static str),
    /// Event rejected before storage. The message names the rule, never the event content.
    InvalidEvent(&'static str),
    /// A session id in a report scope that has no events in the log. Maps to `not_found`.
    NotFound,
    /// Writing a report file failed.
    Io(std::io::Error),
    Storage(rusqlite::Error),
    Json(serde_json::Error),
}

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRequest(reason) | Self::InvalidEvent(reason) => f.write_str(reason),
            Self::NotFound => f.write_str("session not found in the audit log"),
            Self::Io(_) => f.write_str("audit file error"),
            Self::Storage(_) => f.write_str("audit storage error"),
            Self::Json(_) => f.write_str("audit event encoding error"),
        }
    }
}

impl std::error::Error for AuditError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Storage(e) => Some(e),
            Self::Json(e) => Some(e),
            Self::Io(e) => Some(e),
            Self::InvalidRequest(_) | Self::InvalidEvent(_) | Self::NotFound => None,
        }
    }
}

impl AuditError {
    /// Wire error code (INTERFACES.md). Storage, encoding and file failures are `internal`.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidRequest(_) => ErrorCode::InvalidArgument,
            Self::NotFound => ErrorCode::NotFound,
            Self::InvalidEvent(_) | Self::Io(_) | Self::Storage(_) | Self::Json(_) => {
                ErrorCode::Internal
            }
        }
    }
}

impl From<std::io::Error> for AuditError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<rusqlite::Error> for AuditError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Storage(e)
    }
}

impl From<serde_json::Error> for AuditError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// Runs before SQLite opens the file, so it is never readable by others. An existing file is changed by
/// path, because opening and closing it here would drop the locks of another connection in this process.
#[cfg(unix)]
fn make_owner_only(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let created = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path);
    match created {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        }
        other => other.map(drop),
    }
}

pub struct AuditLog {
    conn: Connection,
}

impl AuditLog {
    /// Opens or creates the database file and its schema, in WAL mode. On Unix the file is owner-only
    /// (0600); SQLite gives the `-wal` and `-shm` files the same mode.
    pub fn open(path: &Path) -> Result<Self, AuditError> {
        #[cfg(unix)]
        make_owner_only(path)?;
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self, AuditError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Appends one event. There is no update or delete API.
    ///
    /// Callers must redact `message` and `details` first. This function does not redact.
    /// `occurred_at` must be whole-second UTC (`YYYY-MM-DDTHH:MM:SSZ`), because ordering compares strings.
    pub fn append(&self, event: &SecurityEvent) -> Result<(), AuditError> {
        if !is_canonical_utc(&event.occurred_at) {
            return Err(AuditError::InvalidEvent(
                "occurredAt must be whole-second UTC, YYYY-MM-DDTHH:MM:SSZ",
            ));
        }
        let category = match serde_json::to_value(event.category)? {
            serde_json::Value::String(s) => s,
            _ => return Err(AuditError::InvalidEvent("category must be a string")),
        };
        let json = serde_json::to_string(event)?;
        self.conn.execute(
            "INSERT INTO events (id, occurred_at, category, session_id, json) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![event.id, event.occurred_at, category, event.session_id, json],
        )?;
        Ok(())
    }

    /// Returns events newest first, ordered by `(occurredAt, id)` descending.
    ///
    /// `from` and `to` are inclusive. Cursor and limit errors are returned before any read.
    pub fn history(
        &self,
        req: &GetAuditHistoryRequest,
    ) -> Result<GetAuditHistoryResponse, AuditError> {
        let limit = match req.limit.unwrap_or(DEFAULT_LIMIT) {
            n @ 1..=MAX_LIMIT => n,
            _ => {
                return Err(AuditError::InvalidRequest(
                    "limit must be between 1 and 200",
                ));
            }
        };
        let cursor = req.cursor.as_deref().map(parse_cursor).transpose()?;
        for bound in [&req.from, &req.to].into_iter().flatten() {
            if !is_canonical_utc(bound) {
                return Err(AuditError::InvalidRequest(
                    "time bounds must be whole-second UTC, YYYY-MM-DDTHH:MM:SSZ",
                ));
            }
        }

        // Fetch one extra row to learn whether another page exists.
        let mut stmt = self.conn.prepare(
            "SELECT json, occurred_at, id FROM events
             WHERE (?1 IS NULL OR session_id = ?1)
               AND (?2 IS NULL OR occurred_at >= ?2)
               AND (?3 IS NULL OR occurred_at <= ?3)
               AND (?4 IS NULL OR (occurred_at, id) < (?4, ?5))
             ORDER BY occurred_at DESC, id DESC
             LIMIT ?6",
        )?;
        let (cursor_at, cursor_id) = match cursor {
            Some((at, id)) => (Some(at), Some(id)),
            None => (None, None),
        };
        let rows = stmt
            .query_map(
                params![
                    req.session_id,
                    req.from,
                    req.to,
                    cursor_at,
                    cursor_id,
                    i64::from(limit) + 1
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;

        let has_more = rows.len() > limit as usize;
        let page = &rows[..rows.len().min(limit as usize)];
        let next_cursor = match (has_more, page.last()) {
            (true, Some((_, at, id))) => Some(format!("{at}|{id}")),
            _ => None,
        };
        let items = page
            .iter()
            .map(|(json, _, _)| serde_json::from_str::<SecurityEvent>(json))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(GetAuditHistoryResponse { items, next_cursor })
    }

    /// Every event in `scope`, newest first. An empty `sessionIds` means all sessions and sessionless events.
    /// A listed session with no events at all gives `NotFound`, whatever the time bounds.
    /// shortcut: loads the whole scope into memory; page it when logs outgrow a report.
    pub(crate) fn events_in_scope(
        &self,
        scope: &ReportScope,
    ) -> Result<Vec<SecurityEvent>, AuditError> {
        let mut sessions: Vec<Option<&str>> = Vec::new();
        for id in &scope.session_ids {
            if sessions.contains(&Some(id.as_str())) {
                continue;
            }
            let known: bool = self.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM events WHERE session_id = ?1)",
                params![id],
                |r| r.get(0),
            )?;
            if !known {
                return Err(AuditError::NotFound);
            }
            sessions.push(Some(id));
        }
        if sessions.is_empty() {
            sessions.push(None);
        }
        let mut all = Vec::new();
        for session in sessions {
            let mut cursor = None;
            loop {
                let page = self.history(&GetAuditHistoryRequest {
                    session_id: session.map(str::to_owned),
                    from: scope.from.clone(),
                    to: scope.to.clone(),
                    cursor,
                    limit: Some(MAX_LIMIT),
                })?;
                all.extend(page.items);
                match page.next_cursor {
                    Some(c) => cursor = Some(c),
                    None => break,
                }
            }
        }
        all.sort_by(|a, b| (&b.occurred_at, &b.id).cmp(&(&a.occurred_at, &a.id)));
        Ok(all)
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ`. Only digit and separator positions are checked, not calendar ranges.
fn is_canonical_utc(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 20
        && b.iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            10 => c == b'T',
            13 | 16 => c == b':',
            19 => c == b'Z',
            _ => c.is_ascii_digit(),
        })
}

/// Splits `occurredAt|id` and checks both halves. Fails closed on anything else.
fn parse_cursor(cursor: &str) -> Result<(&str, &str), AuditError> {
    const INVALID: AuditError = AuditError::InvalidRequest("cursor is invalid");
    let (at, id) = cursor.split_once('|').ok_or(INVALID)?;
    let id_ok = id.len() > "evt_".len()
        && id.starts_with("evt_")
        && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    if !is_canonical_utc(at) || !id_ok {
        return Err(INVALID);
    }
    Ok((at, id))
}
