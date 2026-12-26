//! Evidence report and event builder tests. Synthetic data only.

use sentinel_audit::events::{approval_event, decision_event, new_id, warning_event};
use sentinel_audit::{AuditError, AuditLog, build_report, export_report};
use sentinel_types::{
    ApprovalStatus, Capability, CapabilityName, Effect, EnforcementCapabilities, EnforcementStatus,
    ErrorCode, EventCategory, GetAuditHistoryRequest, Platform, PolicyDecision, Provenance,
    ReasonCode, ReportFormat, ReportScope,
};

const NOW: &str = "2026-12-20T12:00:00Z";

fn caps(verified: &[CapabilityName]) -> EnforcementCapabilities {
    use CapabilityName::*;
    EnforcementCapabilities {
        platform: Platform::Macos,
        capabilities: [
            ActionAuthorization,
            FileAccessControl,
            NetworkEgressControl,
            ProcessIsolation,
            EnvSecretScrubbing,
            ApprovalGate,
        ]
        .into_iter()
        .map(|name| Capability {
            name,
            status: EnforcementStatus::Enforced,
            verified: verified.contains(&name),
            evidence_ref: verified.contains(&name).then(|| "test".to_owned()),
            notes: None,
        })
        .collect(),
        provenance: Provenance::Real,
    }
}

fn decision(n: u32, effect: Effect, approval: Option<&str>, prov: Provenance) -> PolicyDecision {
    PolicyDecision {
        id: format!("dec_{n:03}"),
        action_id: format!("act_{n:03}"),
        effect,
        reason_code: if effect == Effect::Allow {
            ReasonCode::ExplicitAllow
        } else {
            ReasonCode::NoMatchingAllow
        },
        reason: "fixed reason".to_owned(),
        matched_rule_ids: vec![],
        evaluator_version: "v".to_owned(),
        contract_id: Some(format!("ctr_{}", n % 2)),
        approval_id: approval.map(str::to_owned),
        decided_at: format!("2026-12-20T10:00:{n:02}Z"),
        provenance: prov,
    }
}

fn scope(ids: &[&str]) -> ReportScope {
    ReportScope {
        session_ids: ids.iter().map(|s| (*s).to_owned()).collect(),
        from: None,
        to: None,
    }
}

/// ses_a: allow, deny, approved-allow (approval apr_1), expired-deny (apr_2). ses_b: one deny.
fn seeded(prov: Provenance) -> AuditLog {
    let log = AuditLog::open_in_memory().unwrap();
    let rows = [
        ("ses_a", decision(1, Effect::Allow, None, prov)),
        ("ses_a", decision(2, Effect::Deny, None, prov)),
        ("ses_a", decision(3, Effect::Allow, Some("apr_1"), prov)),
        ("ses_a", decision(4, Effect::Deny, Some("apr_2"), prov)),
        ("ses_b", decision(5, Effect::Deny, None, prov)),
    ];
    for (s, d) in &rows {
        log.append(&decision_event(s, d)).unwrap();
    }
    for (id, status, at) in [
        ("apr_1", ApprovalStatus::Pending, "2026-12-20T10:00:01Z"),
        ("apr_1", ApprovalStatus::Approved, "2026-12-20T10:00:03Z"),
        ("apr_2", ApprovalStatus::Pending, "2026-12-20T10:00:02Z"),
        ("apr_2", ApprovalStatus::Expired, "2026-12-20T10:00:04Z"),
    ] {
        log.append(&approval_event("ses_a", id, status, at, prov))
            .unwrap();
    }
    log
}

fn build(log: &AuditLog, s: ReportScope) -> sentinel_types::EvidenceReport {
    build_report(log, s, ReportFormat::Json, &caps(&[]), NOW)
        .unwrap()
        .0
}

#[test]
fn counts_and_contracts() {
    let log = seeded(Provenance::Real);
    let r = build(&log, scope(&[]));
    let s = r.summary;
    assert_eq!(
        (
            s.decisions_total,
            s.allowed,
            s.denied,
            s.require_approval,
            s.approvals_expired,
            s.events_total
        ),
        (5, 2, 3, 2, 1, 9)
    );
    assert_eq!(r.contract_ids, ["ctr_0", "ctr_1"]);
    assert!(r.redacted && r.id.starts_with("rpt_") && r.output_path.is_none());
}

#[test]
fn scope_filters_by_session_and_time() {
    let log = seeded(Provenance::Real);
    let b = build(&log, scope(&["ses_b"]));
    assert_eq!((b.summary.decisions_total, b.summary.events_total), (1, 1));
    let both = build(&log, scope(&["ses_a", "ses_b", "ses_a"]));
    assert_eq!(both.summary.events_total, 9);
    let timed = build(
        &log,
        ReportScope {
            session_ids: vec![],
            from: Some("2026-12-20T10:00:03Z".into()),
            to: Some("2026-12-20T10:00:04Z".into()),
        },
    );
    // decision 3 and 4, approval apr_1 approved at :03, apr_2 expired at :04.
    assert_eq!(
        (
            timed.summary.decisions_total,
            timed.summary.approvals_expired,
            timed.summary.events_total
        ),
        (2, 1, 4)
    );
}

#[test]
fn unknown_session_and_bad_bounds_are_errors() {
    let log = seeded(Provenance::Real);
    let err = build_report(
        &log,
        scope(&["ses_nope"]),
        ReportFormat::Json,
        &caps(&[]),
        NOW,
    )
    .unwrap_err();
    assert!(matches!(err, AuditError::NotFound));
    assert_eq!(err.code(), ErrorCode::NotFound);
    let bad = ReportScope {
        session_ids: vec![],
        from: Some("yesterday".into()),
        to: None,
    };
    let err = build_report(&log, bad, ReportFormat::Json, &caps(&[]), NOW).unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidArgument);
}

#[test]
fn limitations_list_every_unverified_capability() {
    use CapabilityName::*;
    let log = seeded(Provenance::Real);
    let none = build(&log, scope(&[]));
    assert_eq!(none.limitations.len(), 8);
    for name in [
        "action_authorization",
        "file_access_control",
        "network_egress_control",
        "process_isolation",
        "env_secret_scrubbing",
        "approval_gate",
    ] {
        assert!(
            none.limitations.iter().any(|l| l.starts_with(name)),
            "{name}"
        );
    }
    let (some, _) = build_report(
        &log,
        scope(&[]),
        ReportFormat::Json,
        &caps(&[ApprovalGate, FileAccessControl]),
        NOW,
    )
    .unwrap();
    assert_eq!(some.limitations.len(), 6);
    assert!(
        !some
            .limitations
            .iter()
            .any(|l| l.starts_with("approval_gate"))
    );
    let (all, _) = build_report(
        &log,
        scope(&[]),
        ReportFormat::Json,
        &caps(&[
            ActionAuthorization,
            FileAccessControl,
            NetworkEgressControl,
            ProcessIsolation,
            EnvSecretScrubbing,
            ApprovalGate,
        ]),
        NOW,
    )
    .unwrap();
    // Only the two fixed lines are left.
    assert_eq!(all.limitations.len(), 2);
    assert!(all.limitations[1].starts_with("refused by the hook itself:"));
    assert!(all.limitations[0].starts_with("uncovered paths:"));
    assert!(all.limitations[0].contains("@ mentions"));
}

/// The limits apply to sessions SENTINEL started, so they prove nothing about simulated or mock data.
#[test]
fn verified_limits_are_not_claimed_for_data_that_is_not_real() {
    let verified = caps(&[CapabilityName::FileAccessControl]);
    let report = |p| {
        build_report(&seeded(p), scope(&[]), ReportFormat::Json, &verified, NOW)
            .unwrap()
            .0
    };
    let claimed = |r: &sentinel_types::EvidenceReport| {
        r.enforcement_snapshot
            .capabilities
            .iter()
            .filter(|c| c.verified)
            .count()
    };
    assert_eq!(claimed(&report(Provenance::Real)), 1);
    for p in [Provenance::Simulated, Provenance::Mock] {
        let r = report(p);
        assert_eq!(claimed(&r), 0, "{p:?}");
        assert!(
            r.limitations
                .iter()
                .any(|l| l.contains("file_access_control") && l.contains("not verified")),
            "{:?}",
            r.limitations
        );
    }
}

#[test]
fn provenance_is_the_weakest_in_scope() {
    assert_eq!(
        build(&seeded(Provenance::Real), scope(&[])).provenance,
        Provenance::Real
    );
    let sim = build(&seeded(Provenance::Simulated), scope(&[]));
    assert_eq!(sim.provenance, Provenance::Simulated);
    assert!(
        sim.limitations
            .iter()
            .any(|l| l.starts_with("simulated session"))
    );
    let mock = build(&seeded(Provenance::Mock), scope(&[]));
    assert_eq!(mock.provenance, Provenance::Mock);
    assert!(mock.limitations.iter().any(|l| l.starts_with("mock data")));
    // One simulated event among real ones downgrades only the scopes that include it.
    let log = seeded(Provenance::Real);
    log.append(&decision_event(
        "ses_c",
        &decision(9, Effect::Deny, None, Provenance::Simulated),
    ))
    .unwrap();
    assert_eq!(build(&log, scope(&["ses_a"])).provenance, Provenance::Real);
    assert_eq!(build(&log, scope(&[])).provenance, Provenance::Simulated);
}

#[test]
fn writer_outputs_both_formats_with_header_and_no_resources() {
    let dir = std::env::temp_dir().join(format!("sentinel-audit-rpt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let log = seeded(Provenance::Simulated);
    let json = export_report(
        &log,
        scope(&[]),
        ReportFormat::Json,
        &caps(&[]),
        NOW,
        &dir.join("evidence"),
    )
    .unwrap();
    let md = export_report(
        &log,
        scope(&[]),
        ReportFormat::Markdown,
        &caps(&[]),
        NOW,
        &dir.join("evidence"),
    )
    .unwrap();
    let j = std::fs::read_to_string(json.output_path.as_ref().unwrap()).unwrap();
    let parsed: sentinel_types::EvidenceReport = serde_json::from_str(&j).unwrap();
    // The file must not carry the local path; the returned report does.
    assert!(!j.contains("outputPath") && !j.contains("evidence"));
    assert_eq!(
        parsed,
        sentinel_types::EvidenceReport {
            output_path: None,
            ..json.clone()
        }
    );
    assert!(parsed.redacted);
    let m = std::fs::read_to_string(md.output_path.as_ref().unwrap()).unwrap();
    assert!(m.contains("**Provenance: simulated.**"), "{m}");
    assert!(m.contains("not proof of protection"));
    assert!(m.contains("- Decisions: 5") && m.contains("- Approvals expired: 1"));
    assert!(m.contains("file_access_control: enforced, unverified"));
    assert!(m.contains("simulated session"));
    assert!(m.contains("2026-12-20T10:00:01Z allow explicit_allow: fixed reason (dec_001)"));
    assert!(md.output_path.unwrap().ends_with(".md"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn builders_hold_ids_and_enums_only() {
    let d = decision(1, Effect::Deny, Some("apr_1"), Provenance::Simulated);
    let e = decision_event("ses_a", &d);
    assert_eq!(e.category, EventCategory::Decision);
    assert_eq!(e.decision_id.as_deref(), Some("dec_001"));
    assert_eq!(e.message, "deny (no_matching_allow): fixed reason");
    let back: PolicyDecision =
        serde_json::from_value(e.details.unwrap()["decision"].clone()).unwrap();
    assert_eq!(back, d);
    let a = approval_event(
        "ses_a",
        "apr_1",
        ApprovalStatus::Expired,
        NOW,
        Provenance::Real,
    );
    assert_eq!(a.details.unwrap()["status"], "expired");
    assert!(
        warning_event(EventCategory::Integration, "x", NOW, Provenance::Real)
            .details
            .is_none()
    );
    let (x, y) = (new_id("evt_"), new_id("evt_"));
    assert_ne!(x, y);
    assert!(x < y);
    // Ids are accepted as paging cursors.
    let log = AuditLog::open_in_memory().unwrap();
    for _ in 0..3 {
        log.append(&decision_event("ses_a", &d)).unwrap();
    }
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = log
            .history(&GetAuditHistoryRequest {
                session_id: None,
                from: None,
                to: None,
                cursor,
                limit: Some(1),
            })
            .unwrap();
        seen.extend(page.items.into_iter().map(|e| e.id));
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    assert_eq!(seen.len(), 3);
}

/// The log file is moved away (appends fail) and back again (appends work).
#[cfg(unix)]
#[test]
fn lost_records_are_counted_warned_once_and_reported() {
    let dir = std::env::temp_dir().join(format!("sentinel-audit-lost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (path, away) = (dir.join("audit.sqlite"), dir.join("away"));
    let log = AuditLog::open(&path).unwrap();
    let event = |n| decision_event("ses_a", &decision(n, Effect::Allow, None, Provenance::Real));
    let lost_lines = |scope: ReportScope| -> Vec<String> {
        build(&log, scope)
            .limitations
            .into_iter()
            .filter(|l| l.contains("could not be written"))
            .collect()
    };
    let systems = || {
        log.history(&GetAuditHistoryRequest {
            session_id: None,
            from: None,
            to: None,
            cursor: None,
            limit: None,
        })
        .unwrap()
        .items
        .into_iter()
        .filter(|e| e.category == EventCategory::System)
        .collect::<Vec<_>>()
    };
    log.append(&event(1)).unwrap();
    assert!(lost_lines(scope(&[])).is_empty());

    std::fs::rename(&path, &away).unwrap();
    for n in [2, 3] {
        assert!(matches!(log.append(&event(n)), Err(AuditError::Replaced)));
    }
    // A different file at the path is no better than none.
    std::fs::write(&path, "").unwrap();
    assert!(matches!(log.append(&event(4)), Err(AuditError::Replaced)));
    // Not yet recorded: the report already says so.
    assert!(lost_lines(scope(&[]))[0].starts_with("3 audit record(s)"));

    std::fs::rename(&away, &path).unwrap();
    log.append(&event(5)).unwrap();
    log.append(&event(6)).unwrap();
    let warnings = systems();
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0].message,
        "3 audit record(s) could not be written."
    );
    assert_eq!(
        warnings[0].details.as_ref().unwrap()["since"],
        "2026-12-20T10:00:02Z"
    );
    // Once, not twice; a session scope says it too.
    for s in [scope(&[]), scope(&["ses_a"])] {
        let lines = lost_lines(s);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("3 audit record(s)"), "{lines:?}");
    }
    // Time ranges wholly before or after the gap do not.
    for (from, to) in [
        (None, Some("2026-12-20T10:00:01Z")),
        (Some("2026-12-20T10:00:06Z"), None),
    ] {
        let s = ReportScope {
            session_ids: vec![],
            from: from.map(str::to_owned),
            to: to.map(str::to_owned),
        };
        assert!(lost_lines(s).is_empty(), "{from:?} {to:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Scopes are read with one query: sessions, time bounds and order must hold past a history page.
#[test]
fn a_large_multi_session_scope_is_complete_and_ordered() {
    let log = AuditLog::open_in_memory().unwrap();
    for n in 0..450u32 {
        let mut d = decision(n, Effect::Deny, None, Provenance::Real);
        d.decided_at = format!("2026-12-20T10:{:02}:{:02}Z", n / 60, n % 60);
        log.append(&decision_event(
            ["ses_a", "ses_b", "ses_c"][n as usize % 3],
            &d,
        ))
        .unwrap();
    }
    let (report, decisions) = build_report(
        &log,
        scope(&["ses_b", "ses_a", "ses_b"]),
        ReportFormat::Json,
        &caps(&[]),
        NOW,
    )
    .unwrap();
    assert_eq!(report.summary.events_total, 300);
    assert!(
        decisions
            .windows(2)
            .all(|w| w[0].decided_at < w[1].decided_at)
    );
    assert_eq!(build(&log, scope(&[])).summary.events_total, 450);
}
