use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::Provenance;
use crate::enforcement::EnforcementCapabilities;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReportFormat {
    Json,
    Markdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ReportScope {
    pub session_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub to: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ReportSummary {
    pub decisions_total: u32,
    pub allowed: u32,
    pub denied: u32,
    pub require_approval: u32,
    pub approvals_expired: u32,
    pub events_total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct EvidenceReport {
    pub id: String,
    pub generated_at: String,
    pub scope: ReportScope,
    pub contract_ids: Vec<String>,
    pub summary: ReportSummary,
    pub enforcement_snapshot: EnforcementCapabilities,
    /// Must list every unverified capability in scope.
    pub limitations: Vec<String>,
    /// Must be `true`. Export is refused otherwise (enforced by the backend, not at the wire layer).
    pub redacted: bool,
    pub format: ReportFormat,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub output_path: Option<String>,
    pub provenance: Provenance,
}
