use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::Provenance;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Denied,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ApprovalRequest {
    pub id: String,
    pub action_id: String,
    pub session_id: String,
    pub summary: String,
    pub status: ApprovalStatus,
    pub requested_at: String,
    pub expires_at: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub resolved_at: Option<String>,
    pub provenance: Provenance,
}
