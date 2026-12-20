use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::{EnforcementStatus, Platform, Provenance};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CapabilityName {
    ActionAuthorization,
    FileAccessControl,
    NetworkEgressControl,
    ProcessIsolation,
    EnvSecretScrubbing,
    ApprovalGate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct Capability {
    pub name: CapabilityName,
    pub status: EnforcementStatus,
    pub verified: bool,
    /// Required when `verified` is true.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub evidence_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct EnforcementCapabilities {
    pub platform: Platform,
    pub capabilities: Vec<Capability>,
    pub provenance: Provenance,
}
