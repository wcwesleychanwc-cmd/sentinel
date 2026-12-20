use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::{ActionKind, Effect, Provenance};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ActionSource {
    ClaudeCodeHook,
    McpGateway,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ActionRequest {
    pub id: String,
    pub session_id: String,
    pub agent_id: String,
    pub action_kind: ActionKind,
    /// Untrusted: as requested by the agent.
    pub resource: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub normalized_resource: Option<String>,
    pub source: ActionSource,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub payload_summary: Option<String>,
    pub requested_at: String,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReasonCode {
    ExplicitAllow,
    ExplicitDeny,
    NoMatchingAllow,
    NoApprovedContract,
    SessionNotActive,
    ApprovalRequired,
    ApprovalDenied,
    ApprovalExpired,
    Revoked,
    EvaluatorError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct PolicyDecision {
    pub id: String,
    pub action_id: String,
    pub effect: Effect,
    pub reason_code: ReasonCode,
    pub reason: String,
    pub matched_rule_ids: Vec<String>,
    pub evaluator_version: String,
    /// Null when there is no approved contract.
    #[serde(default)]
    pub contract_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub approval_id: Option<String>,
    pub decided_at: String,
    pub provenance: Provenance,
}
