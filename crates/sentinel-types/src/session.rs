use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::{EnforcementStatus, ErrorEnvelope, Platform, Provenance};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SessionState {
    Created,
    Starting,
    Active,
    Stopping,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ProtectedSession {
    pub id: String,
    pub agent_id: String,
    pub contract_id: String,
    pub state: SessionState,
    pub enforcement_level: EnforcementStatus,
    pub platform: Platform,
    /// Absolute local path. Redacted in exports.
    pub workspace_root: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub stopped_at: Option<String>,
    /// Present when state is `failed`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub error: Option<ErrorEnvelope>,
    pub provenance: Provenance,
}
