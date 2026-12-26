use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::Provenance;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentKind {
    ClaudeCode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AgentStatus {
    Unconfigured,
    Configured,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct Agent {
    pub id: String,
    pub kind: AgentKind,
    pub display_name: String,
    pub status: AgentStatus,
    pub provenance: Provenance,
    pub created_at: String,
    pub updated_at: String,
}
