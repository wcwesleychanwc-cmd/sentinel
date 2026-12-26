//! Evidence report: a pure build from the log plus a capabilities snapshot, and a writer for one file.
//! Only decision and approval events feed the counts. The markdown lists decision lines (effect, reason code,
//! reason, id, time) and never a resource: events do not hold one.

use std::fmt::Write as _;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::Path;

use sentinel_types::{
    Effect, EnforcementCapabilities, EnforcementStatus, EventCategory, EvidenceReport,
    PolicyDecision, Provenance, ReportFormat, ReportScope, ReportSummary, SecurityEvent,
};

use crate::{
    AuditError, AuditLog,
    events::{new_id, plain},
};

fn rank(p: Provenance) -> u8 {
    match p {
        Provenance::Real => 0,
        Provenance::Mock => 1,
        Provenance::Simulated => 2,
    }
}

fn decision_of(e: &SecurityEvent) -> Option<PolicyDecision> {
    let v = e.details.as_ref()?.get("decision")?;
    serde_json::from_value(v.clone()).ok()
}

/// Builds the report and returns the decisions it counted, oldest first (for the markdown).
/// `now` is whole-second UTC. `redacted` is always `true`: events never hold resources or prompts.
pub fn build_report(
    log: &AuditLog,
    scope: ReportScope,
    format: ReportFormat,
    capabilities: &EnforcementCapabilities,
    now: &str,
) -> Result<(EvidenceReport, Vec<PolicyDecision>), AuditError> {
    let events = log.events_in_scope(&scope)?;
    let mut summary = ReportSummary {
        decisions_total: 0,
        allowed: 0,
        denied: 0,
        require_approval: 0,
        approvals_expired: 0,
        events_total: events.len() as u32,
    };
    let (mut decisions, mut unreadable) = (Vec::new(), 0u32);
    for e in &events {
        match e.category {
            EventCategory::Decision => {
                summary.decisions_total += 1;
                match decision_of(e) {
                    Some(d) => {
                        match d.effect {
                            Effect::Allow => summary.allowed += 1,
                            Effect::Deny => summary.denied += 1,
                            Effect::RequireApproval => {}
                        }
                        // A final decision is never `require_approval`; one that went through the gate has an approvalId.
                        if d.approval_id.is_some() || d.effect == Effect::RequireApproval {
                            summary.require_approval += 1;
                        }
                        decisions.push(d);
                    }
                    None => unreadable += 1,
                }
            }
            EventCategory::Approval => {
                let status = e.details.as_ref().and_then(|d| d.get("status"));
                if status.and_then(|s| s.as_str()) == Some("expired") {
                    summary.approvals_expired += 1;
                }
            }
            _ => {}
        }
    }
    decisions.reverse();
    let mut contract_ids: Vec<String> = decisions
        .iter()
        .filter_map(|d| d.contract_id.clone())
        .collect();
    contract_ids.sort();
    contract_ids.dedup();

    let provenance = events
        .iter()
        .map(|e| e.provenance)
        .chain([capabilities.provenance])
        .max_by_key(|p| rank(*p))
        .unwrap_or(Provenance::Real);

    // The operating system limits apply to real sessions only, so a report that covers any other data
    // shows none of them as proven.
    let mut capabilities = capabilities.clone();
    if provenance != Provenance::Real {
        for c in capabilities.capabilities.iter_mut().filter(|c| c.verified) {
            c.verified = false;
            c.status = EnforcementStatus::Advisory;
            c.evidence_ref = None;
            c.notes = Some("Not applied to simulated or mock sessions.".to_owned());
        }
    }
    let mut limitations: Vec<String> = capabilities
        .capabilities
        .iter()
        .filter(|c| !c.verified)
        .map(|c| {
            format!(
                "{}: not verified (reported status: {}). Not proven protection.",
                plain(c.name),
                plain(c.status)
            )
        })
        .collect();
    if events.iter().any(|e| e.provenance == Provenance::Simulated) {
        limitations.push(
            "simulated session: decisions come from a simulated session, not a protected one."
                .to_owned(),
        );
    }
    if events.iter().any(|e| e.provenance == Provenance::Mock) {
        limitations.push("mock data: some events are synthetic demo data.".to_owned());
    }
    let lost = log.recorded_losses(&scope)? + u64::from(log.unreported_losses());
    if lost > 0 {
        limitations.push(format!(
            "{lost} audit record(s) could not be written in this time range (any session), so this report is incomplete."
        ));
    }
    // Threat model T17.
    limitations.push(
        "uncovered paths: actions that never pass a hook are not checked or listed here, including @ mentions, \
         skill shell commands, Monitor, some subagent and cloud paths, and MCP servers outside a gateway."
            .to_owned(),
    );
    limitations.push(
        "refused by the hook itself: calls it blocks without asking SENTINEL, such as WebSearch or any call made \
         while the app is not running, are not listed here."
            .to_owned(),
    );
    if unreadable > 0 {
        limitations.push(format!(
            "{unreadable} decision event(s) could not be read and are counted in the total only."
        ));
    }
    let report = EvidenceReport {
        id: new_id("rpt_"),
        generated_at: now.to_owned(),
        scope,
        contract_ids,
        summary,
        enforcement_snapshot: capabilities,
        limitations,
        redacted: true,
        format,
        output_path: None,
        provenance,
    };
    Ok((report, decisions))
}

fn line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

pub fn render_markdown(report: &EvidenceReport, decisions: &[PolicyDecision]) -> String {
    let mut m = String::from("# SENTINEL evidence report\n\n");
    let p = plain(report.provenance);
    let _ = match report.provenance {
        Provenance::Real => writeln!(m, "**Provenance: real.**\n"),
        _ => writeln!(
            m,
            "**Provenance: {p}.** This report includes {p} data and is not proof of protection.\n"
        ),
    };
    let sessions = if report.scope.session_ids.is_empty() {
        "all".to_owned()
    } else {
        report.scope.session_ids.join(", ")
    };
    let _ = writeln!(m, "- Report: {}", report.id);
    let _ = writeln!(m, "- Generated: {}", report.generated_at);
    let _ = writeln!(
        m,
        "- Scope: sessions {sessions}; from {}; to {}",
        report.scope.from.as_deref().unwrap_or("start"),
        report.scope.to.as_deref().unwrap_or("now")
    );
    let _ = writeln!(
        m,
        "- Redacted: yes (no resources, commands, prompts or secrets)\n"
    );
    let s = &report.summary;
    let _ = writeln!(m, "## Summary\n");
    for (name, n) in [
        ("Decisions", s.decisions_total),
        ("Allowed", s.allowed),
        ("Denied", s.denied),
        ("Went through approval", s.require_approval),
        ("Approvals expired", s.approvals_expired),
        ("Events", s.events_total),
    ] {
        let _ = writeln!(m, "- {name}: {n}");
    }
    let _ = writeln!(m, "\nContracts: {}\n", report.contract_ids.join(", "));
    let _ = writeln!(m, "## Limitations\n");
    for l in &report.limitations {
        let _ = writeln!(m, "- {}", line(l));
    }
    let snap = &report.enforcement_snapshot;
    let _ = writeln!(m, "\n## Enforcement snapshot ({})\n", plain(snap.platform));
    for c in &snap.capabilities {
        let _ = writeln!(
            m,
            "- {}: {}, {}",
            plain(c.name),
            plain(c.status),
            if c.verified { "verified" } else { "unverified" }
        );
    }
    let _ = writeln!(m, "\n## Decisions\n");
    for d in decisions {
        let _ = writeln!(
            m,
            "- {} {} {}: {} ({})",
            d.decided_at,
            plain(d.effect),
            plain(d.reason_code),
            line(&d.reason),
            d.id
        );
    }
    m
}

/// Builds the report and writes it to `<out_dir>/<report id>.json|.md` (new file, mode 0600 on Unix).
/// Returns the report with `outputPath` set (the file itself has no `outputPath`). Refuses a report that is not `redacted`.
pub fn export_report(
    log: &AuditLog,
    scope: ReportScope,
    format: ReportFormat,
    capabilities: &EnforcementCapabilities,
    now: &str,
    out_dir: &Path,
) -> Result<EvidenceReport, AuditError> {
    let (mut report, decisions) = build_report(log, scope, format, capabilities, now)?;
    if !report.redacted {
        return Err(AuditError::InvalidEvent("report is not redacted"));
    }
    std::fs::create_dir_all(out_dir)?;
    let ext = match format {
        ReportFormat::Json => "json",
        ReportFormat::Markdown => "md",
    };
    let path = out_dir.join(format!("{}.{ext}", report.id));
    let body = match format {
        ReportFormat::Json => serde_json::to_string_pretty(&report)?,
        ReportFormat::Markdown => render_markdown(&report, &decisions),
    };
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&path)?.write_all(body.as_bytes())?;
    // Set after the body: a shared report must not carry the local path, which names the user.
    report.output_path = Some(path.to_string_lossy().into_owned());
    Ok(report)
}
