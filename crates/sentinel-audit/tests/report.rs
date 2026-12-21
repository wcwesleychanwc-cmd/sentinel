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
    assert_eq!(none.limitations.len(), 6);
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
    assert_eq!(some.limitations.len(), 4);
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
    assert!(all.limitations.is_empty());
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
    assert_eq!(parsed, json);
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
