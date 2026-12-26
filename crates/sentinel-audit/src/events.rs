//! Builders for the `SecurityEvent`s the backend records. Every message and `details` here is made of ids,
//! enum values and the evaluator's fixed reason text. Nothing takes a resource, command, prompt or token.
//! Schemas are in INTERFACES.md (SecurityEvent `details`).

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sentinel_types::{
    ApprovalStatus, Effect, EventCategory, PolicyDecision, Provenance, SecurityEvent, Severity,
};
use serde_json::{Map, Value, json};

static SEQ: AtomicU64 = AtomicU64::new(0);

/// `<prefix><12 hex ms><8 hex process counter><8 hex pid>`. Time first, so ids sort by creation, and unique
/// across runs. Characters are `[a-z0-9_]`, as the audit cursor requires.
pub fn new_id(prefix: &str) -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let n = SEQ.fetch_add(1, Ordering::Relaxed) & 0xffff_ffff;
    format!("{prefix}{ms:012x}{n:08x}{:08x}", std::process::id())
}

fn object(v: Value) -> Option<Map<String, Value>> {
    match v {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

pub(crate) fn plain<T: serde::Serialize>(v: T) -> String {
    match serde_json::to_value(v) {
        Ok(Value::String(s)) => s,
        _ => "unknown".to_owned(),
    }
}

/// category `decision`. `details` is `{ "decision": PolicyDecision }`.
pub fn decision_event(session_id: &str, d: &PolicyDecision) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: d.decided_at.clone(),
        category: EventCategory::Decision,
        severity: if d.effect == Effect::Deny {
            Severity::Warning
        } else {
            Severity::Info
        },
        session_id: Some(session_id.to_owned()),
        decision_id: Some(d.id.clone()),
        message: format!(
            "{} ({}): {}",
            plain(d.effect),
            plain(d.reason_code),
            d.reason
        ),
        details: serde_json::to_value(d)
            .ok()
            .and_then(|v| object(json!({ "decision": v }))),
        provenance: d.provenance,
    }
}

/// category `approval`. `details` is `{ "approvalId", "status" }`; the approval summary is never recorded.
pub fn approval_event(
    session_id: &str,
    approval_id: &str,
    status: ApprovalStatus,
    occurred_at: &str,
    provenance: Provenance,
) -> SecurityEvent {
    let status_text = plain(status);
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::Approval,
        severity: match status {
            ApprovalStatus::Denied | ApprovalStatus::Expired => Severity::Warning,
            _ => Severity::Info,
        },
        session_id: Some(session_id.to_owned()),
        decision_id: None,
        message: format!("Approval {status_text}."),
        details: object(json!({ "approvalId": approval_id, "status": status_text })),
        provenance,
    }
}

/// A warning with a fixed message and no `details`. `message` must be a constant, never request data.
pub fn warning_event(
    category: EventCategory,
    message: &'static str,
    occurred_at: &str,
    provenance: Provenance,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category,
        severity: Severity::Warning,
        session_id: None,
        decision_id: None,
        message: message.to_owned(),
        details: None,
        provenance,
    }
}

/// category `system`. Records that could not be written, the first at `since`.
/// `details` is `{ "lostRecords", "since" }`.
pub(crate) fn records_lost_event(
    lost: u32,
    since: &str,
    occurred_at: &str,
    provenance: Provenance,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::System,
        severity: Severity::Warning,
        session_id: None,
        decision_id: None,
        message: format!("{lost} audit record(s) could not be written."),
        details: object(json!({ "lostRecords": lost, "since": since })),
        provenance,
    }
}

/// category `contract`. `details` is `{ "contractId", "revokedRuleIds", "status" }` (status after the revoke).
pub fn contract_revoked_event(
    session_id: &str,
    contract: &sentinel_types::SecurityContract,
    revoked_rule_ids: &[String],
    occurred_at: &str,
    provenance: Provenance,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::Contract,
        severity: Severity::Warning,
        session_id: Some(session_id.to_owned()),
        decision_id: None,
        message: "Contract permissions revoked.".to_owned(),
        details: object(json!({
            "contractId": contract.id,
            "revokedRuleIds": revoked_rule_ids,
            "status": plain(contract.status),
        })),
        provenance,
    }
}

/// category `contract`. Deny rules were added to the current contract. `details` is
/// `{ "contractId", "addedRuleIds", "status" }`.
pub fn contract_tightened_event(
    session_id: &str,
    contract: &sentinel_types::SecurityContract,
    added_rule_ids: &[String],
    occurred_at: &str,
    provenance: Provenance,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::Contract,
        severity: Severity::Info,
        session_id: Some(session_id.to_owned()),
        decision_id: None,
        message: "Contract tightened after a safety drill.".to_owned(),
        details: object(json!({
            "contractId": contract.id,
            "addedRuleIds": added_rule_ids,
            "status": plain(contract.status),
        })),
        provenance,
    }
}

/// category `session`. The outside-content lock went on, or the user cleared it. `details` is
/// `{ "outsideContentLock": "on" | "off" }`; the site or tool is never recorded.
pub fn outside_content_lock_event(
    session_id: &str,
    on: bool,
    occurred_at: &str,
    provenance: Provenance,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::Session,
        severity: if on {
            Severity::Info
        } else {
            Severity::Warning
        },
        session_id: Some(session_id.to_owned()),
        decision_id: None,
        message: if on {
            "The agent read outside content. Commands and new sites now need approval.".to_owned()
        } else {
            "The user cleared the outside-content lock.".to_owned()
        },
        details: object(json!({ "outsideContentLock": if on { "on" } else { "off" } })),
        provenance,
    }
}

/// category `session`. `details` is `{ "sessionId", "contractId", "state" }`.
pub fn session_stopped_event(
    session: &sentinel_types::ProtectedSession,
    occurred_at: &str,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::Session,
        severity: Severity::Warning,
        session_id: Some(session.id.clone()),
        decision_id: None,
        message: "Session stopped: its contract was revoked.".to_owned(),
        details: object(json!({
            "sessionId": session.id,
            "contractId": session.contract_id,
            "state": plain(session.state),
        })),
        provenance: session.provenance,
    }
}

/// category `contract`. A contract was created and becomes `active`, replacing `superseded_id`.
/// `details` is `{ "contractId", "status", "supersededContractId" }`.
pub fn contract_activated_event(
    session_id: &str,
    contract: &sentinel_types::SecurityContract,
    superseded_id: &str,
    occurred_at: &str,
    provenance: Provenance,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::Contract,
        severity: Severity::Info,
        session_id: Some(session_id.to_owned()),
        decision_id: None,
        message: "Contract activated.".to_owned(),
        details: object(json!({
            "contractId": contract.id,
            "status": plain(contract.status),
            "supersededContractId": superseded_id,
        })),
        provenance,
    }
}

/// category `session`. A new session was bound to a new contract. `details` is `{ "sessionId", "contractId", "state" }`.
pub fn session_started_event(
    session: &sentinel_types::ProtectedSession,
    occurred_at: &str,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::Session,
        severity: Severity::Info,
        session_id: Some(session.id.clone()),
        decision_id: None,
        message: "Session started for a new contract.".to_owned(),
        details: object(json!({
            "sessionId": session.id,
            "contractId": session.contract_id,
            "state": plain(session.state),
        })),
        provenance: session.provenance,
    }
}

/// category `session`. A real session started, stopped or failed. `message` must be a constant.
/// `details` is `{ "sessionId", "contractId", "state" }`.
pub fn session_event(
    session: &sentinel_types::ProtectedSession,
    message: &'static str,
    severity: Severity,
    occurred_at: &str,
) -> SecurityEvent {
    SecurityEvent {
        id: new_id("evt_"),
        occurred_at: occurred_at.to_owned(),
        category: EventCategory::Session,
        severity,
        session_id: Some(session.id.clone()),
        decision_id: None,
        message: message.to_owned(),
        details: object(json!({
            "sessionId": session.id,
            "contractId": session.contract_id,
            "state": plain(session.state),
        })),
        provenance: session.provenance,
    }
}
