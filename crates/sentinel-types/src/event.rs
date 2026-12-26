use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::approval::ApprovalRequest;
use crate::common::Provenance;
use crate::local_model::LocalModelStatus;
use crate::session::ProtectedSession;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EventCategory {
    Session,
    Contract,
    Decision,
    Approval,
    Enforcement,
    Integration,
    LocalModel,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SecurityEvent {
    pub id: String,
    pub occurred_at: String,
    pub category: EventCategory,
    pub severity: Severity,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub decision_id: Option<String>,
    /// Redacted.
    pub message: String,
    /// Redacted. Per-category schema in INTERFACES.md: `{ decision: PolicyDecision }` for `decision`,
    /// `{ approvalId, status }` for `approval`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional, type = "Record<string, unknown>")]
    pub details: Option<serde_json::Map<String, serde_json::Value>>,
    pub provenance: Provenance,
}

/// Stream envelope for `subscribe_events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    content = "payload",
    rename_all = "snake_case",
    deny_unknown_fields
)]
#[ts(export)]
pub enum EventEnvelope {
    SecurityEvent(SecurityEvent),
    ApprovalChanged(ApprovalRequest),
    SessionChanged(ProtectedSession),
    LocalModelChanged(LocalModelStatus),
}
