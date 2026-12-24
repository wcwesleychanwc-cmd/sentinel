//! Audit log tests: round trip, paging, filters, cursor and limit errors, append-only triggers, persistence.
//! All events are synthetic and labelled `provenance: mock`.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use sentinel_audit::{AuditError, AuditLog};
use sentinel_types::{EventCategory, GetAuditHistoryRequest, Provenance, SecurityEvent, Severity};
use serde_json::json;

const SESSION_A: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const SESSION_B: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const MARKER: &str = "SYNTHETIC-MARKER-DO-NOT-LEAK";

fn event_id(n: u32) -> String {
    format!("evt_01J9Z3K8V0XQ7T5R2M4N{n:06}")
}

/// Two events share each second, so ordering must use the id tie-break.
fn occurred_at(n: u32) -> String {
    format!("2026-12-20T14:00:{:02}Z", n / 2)
}

fn event(n: u32, session_id: Option<&str>) -> SecurityEvent {
    SecurityEvent {
        id: event_id(n),
        occurred_at: occurred_at(n),
        category: EventCategory::Session,
        severity: Severity::Info,
        session_id: session_id.map(str::to_owned),
        decision_id: None,
        message: format!("synthetic event {n}"),
        details: None,
        provenance: Provenance::Mock,
    }
}

fn req() -> GetAuditHistoryRequest {
    GetAuditHistoryRequest {
        session_id: None,
        from: None,
        to: None,
        cursor: None,
        limit: None,
    }
}

fn expect_err<T>(result: Result<T, AuditError>) -> AuditError {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(e) => e,
    }
}

/// Temporary database file, removed on drop along with its WAL sidecars.
struct TempDb(PathBuf);

impl TempDb {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let name = format!("sentinel-audit-{tag}-{}-{nanos}.db", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut path = self.0.clone().into_os_string();
            path.push(suffix);
            let _ = std::fs::remove_file(path);
        }
    }
}

#[test]
fn round_trip_returns_input_unchanged() {
    let log = AuditLog::open_in_memory().expect("open");
    let mut full = event(1, Some(SESSION_A));
    full.category = EventCategory::Enforcement;
    full.severity = Severity::Warning;
    full.decision_id = Some("dec_01J9Z3K8V0XQ7T5R2M4N6P8S0A".to_owned());
    full.details = Some(
        json!({"actionKind": "file_read", "count": 2})
            .as_object()
            .expect("object")
            .clone(),
    );
    full.provenance = Provenance::Simulated;
    let plain = event(2, None);

    log.append(&full).expect("append full");
    log.append(&plain).expect("append plain");

    let page = log.history(&req()).expect("history");
    assert_eq!(page.items, vec![plain, full]);
    assert_eq!(page.next_cursor, None);
}

#[test]
fn paging_over_120_events_is_stable_and_has_no_duplicates() {
    let log = AuditLog::open_in_memory().expect("open");
    for n in (0..120).rev() {
        log.append(&event(n, None)).expect("append");
    }

    let mut cursor = None;
    let mut sizes = Vec::new();
    let mut ids = Vec::new();
    loop {
        let page = log
            .history(&GetAuditHistoryRequest {
                cursor: cursor.clone(),
                limit: Some(50),
                ..req()
            })
            .expect("page");
        sizes.push(page.items.len());
        ids.extend(page.items.into_iter().map(|e| e.id));
        assert!(sizes.len() <= 3, "more pages than expected");
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }

    assert_eq!(sizes, vec![50, 50, 20]);
    let expected: Vec<String> = (0..120).rev().map(event_id).collect();
    assert_eq!(
        ids, expected,
        "newest first, ties broken by id, no duplicates"
    );
}

#[test]
fn default_limit_is_50() {
    let log = AuditLog::open_in_memory().expect("open");
    for n in 0..60 {
        log.append(&event(n, None)).expect("append");
    }
    let page = log.history(&req()).expect("history");
    assert_eq!(page.items.len(), 50);
    assert!(page.next_cursor.is_some());
}

#[test]
fn limit_zero_and_over_200_are_rejected() {
    let log = AuditLog::open_in_memory().expect("open");
    for limit in [0, 201, u32::MAX] {
        let err = expect_err(log.history(&GetAuditHistoryRequest {
            limit: Some(limit),
            ..req()
        }));
        assert!(
            matches!(err, AuditError::InvalidRequest(_)),
            "limit {limit}"
        );
    }
    let ok = log.history(&GetAuditHistoryRequest {
        limit: Some(200),
        ..req()
    });
    assert!(ok.is_ok(), "200 is the maximum and must be accepted");
}

#[test]
fn invalid_cursor_is_rejected() {
    let log = AuditLog::open_in_memory().expect("open");
    log.append(&event(1, None)).expect("append");
    let bad = [
        "",
        "garbage",
        "2026-12-20T14:00:00Z",
        "2026-12-20 14:00:00Z|evt_01J9Z3K8V0XQ7T5R2M4N6P8S0A",
        "2026-12-20T14:00:00.000Z|evt_01J9Z3K8V0XQ7T5R2M4N6P8S0A",
        "2026-12-20T14:00:00Z|",
        "2026-12-20T14:00:00Z|evt_",
        "2026-12-20T14:00:00Z|xyz_01J9Z3K8V0XQ7T5R2M4N6P8S0A",
        "2026-12-20T14:00:00Z|evt_bad id",
    ];
    for cursor in bad {
        let err = expect_err(log.history(&GetAuditHistoryRequest {
            cursor: Some(cursor.to_owned()),
            ..req()
        }));
        assert!(
            matches!(err, AuditError::InvalidRequest(_)),
            "cursor {cursor:?}"
        );
    }
}

#[test]
fn session_filter_returns_only_that_session() {
    let log = AuditLog::open_in_memory().expect("open");
    for n in 0..10 {
        let session = if n % 2 == 0 { SESSION_A } else { SESSION_B };
        log.append(&event(n, Some(session))).expect("append");
    }
    log.append(&event(10, None)).expect("append");

    let page = log
        .history(&GetAuditHistoryRequest {
            session_id: Some(SESSION_A.to_owned()),
            ..req()
        })
        .expect("history");
    assert_eq!(page.items.len(), 5);
    assert!(
        page.items
            .iter()
            .all(|e| e.session_id.as_deref() == Some(SESSION_A))
    );
}

#[test]
fn time_bounds_are_inclusive() {
    let log = AuditLog::open_in_memory().expect("open");
    for n in 0..120 {
        log.append(&event(n, None)).expect("append");
    }
    // Seconds 10 through 20 hold events 20 through 41.
    let page = log
        .history(&GetAuditHistoryRequest {
            from: Some("2026-12-20T14:00:10Z".to_owned()),
            to: Some("2026-12-20T14:00:20Z".to_owned()),
            limit: Some(200),
            ..req()
        })
        .expect("history");
    assert_eq!(page.items.len(), 22);
    assert_eq!(page.items.first().map(|e| e.id.clone()), Some(event_id(41)));
    assert_eq!(page.items.last().map(|e| e.id.clone()), Some(event_id(20)));
}

#[test]
fn non_canonical_time_bound_is_rejected() {
    let log = AuditLog::open_in_memory().expect("open");
    let err = expect_err(log.history(&GetAuditHistoryRequest {
        from: Some("2026-12-20T14:00:00.5Z".to_owned()),
        ..req()
    }));
    assert!(matches!(err, AuditError::InvalidRequest(_)));
}

#[test]
fn append_rejects_non_canonical_timestamp_and_duplicate_id() {
    let log = AuditLog::open_in_memory().expect("open");
    let mut fractional = event(1, None);
    fractional.occurred_at = "2026-12-20T14:00:00.000Z".to_owned();
    fractional.message = MARKER.to_owned();
    let err = expect_err(log.append(&fractional));
    assert!(matches!(err, AuditError::InvalidEvent(_)));
    assert!(!err.to_string().contains(MARKER));

    let mut duplicate = event(2, None);
    duplicate.message = MARKER.to_owned();
    log.append(&duplicate).expect("first append");
    let err = expect_err(log.append(&duplicate));
    assert!(!err.to_string().contains(MARKER));
    assert_eq!(log.history(&req()).expect("history").items.len(), 1);
}

#[test]
fn update_and_delete_are_rejected_by_trigger() {
    let db = TempDb::new("trigger");
    let log = AuditLog::open(&db.0).expect("open");
    log.append(&event(1, None)).expect("append");

    let raw = Connection::open(&db.0).expect("raw connection");
    let update = raw.execute("UPDATE events SET json = '{}'", []);
    assert!(update.is_err_and(|e| e.to_string().contains("append-only")));
    let delete = raw.execute("DELETE FROM events", []);
    assert!(delete.is_err_and(|e| e.to_string().contains("append-only")));
    let replace = raw.execute(
        "INSERT OR REPLACE INTO events SELECT id, occurred_at, category, session_id, '{}' FROM events",
        [],
    );
    assert!(replace.is_err_and(|e| e.to_string().contains("append-only")));

    let page = log.history(&req()).expect("history");
    assert_eq!(page.items, vec![event(1, None)]);
}

#[test]
fn file_backed_log_persists_across_reopen_in_wal_mode() {
    let db = TempDb::new("reopen");
    {
        let log = AuditLog::open(&db.0).expect("open");
        for n in 0..3 {
            log.append(&event(n, None)).expect("append");
        }
    }

    let raw = Connection::open(&db.0).expect("raw connection");
    let mode: String = raw
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .expect("journal mode");
    assert_eq!(mode, "wal");
    drop(raw);

    let reopened = AuditLog::open(&db.0).expect("reopen");
    let page = reopened.history(&req()).expect("history");
    let expected: Vec<SecurityEvent> = (0..3).rev().map(|n| event(n, None)).collect();
    assert_eq!(page.items, expected);
}

/// Threat T23: the database and its WAL sidecars are owner-only, both when new and when an existing file is looser.
#[cfg(unix)]
#[test]
fn database_files_are_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let db = TempDb::new("mode");
    let mode = |suffix: &str| {
        let path = format!("{}{suffix}", db.0.display());
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    };
    {
        let log = AuditLog::open(&db.0).expect("open");
        log.append(&event(1, None)).expect("append");
        for suffix in ["", "-wal", "-shm"] {
            assert_eq!(mode(suffix), 0o600, "new file {suffix:?}");
        }
    }
    std::fs::set_permissions(&db.0, std::fs::Permissions::from_mode(0o644)).expect("loosen");
    let log = AuditLog::open(&db.0).expect("reopen");
    log.append(&event(2, None)).expect("append");
    for suffix in ["", "-wal", "-shm"] {
        assert_eq!(mode(suffix), 0o600, "existing file {suffix:?}");
    }
}

/// Only allowed decisions of the asked contract count, and each rule is listed once.
#[test]
fn rule_usage_counts_allowed_decisions_of_one_contract() {
    let log = AuditLog::open_in_memory().expect("log");
    let decisions = [
        ("ctr_a", "allow", json!(["rul_2", "rul_1"])),
        ("ctr_a", "allow", json!(["rul_1"])),
        ("ctr_a", "deny", json!(["rul_3"])),
        ("ctr_b", "allow", json!(["rul_4"])),
    ];
    for (n, (contract, effect, rules)) in (0..).zip(decisions) {
        let decision = json!({ "contractId": contract, "effect": effect, "matchedRuleIds": rules });
        log.append(&SecurityEvent {
            category: EventCategory::Decision,
            details: json!({ "decision": decision }).as_object().cloned(),
            ..event(n, Some(SESSION_A))
        })
        .expect("append");
    }
    // Not a decision, and a decision without details: neither may count or fail the query.
    log.append(&event(8, Some(SESSION_A))).expect("append");
    log.append(&SecurityEvent {
        category: EventCategory::Decision,
        ..event(9, Some(SESSION_A))
    })
    .expect("append");

    let used = |id: &str| log.rule_usage(id).expect("usage");
    assert_eq!(used("ctr_a"), (2, vec!["rul_1".into(), "rul_2".into()]));
    assert_eq!(used("ctr_b"), (1, vec!["rul_4".into()]));
    assert_eq!(used("ctr_none"), (0, Vec::new()));
}
