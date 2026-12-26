use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::{ActionKind, Effect, Provenance};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ContractStatus {
    Proposed,
    Active,
    Superseded,
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProposalSource {
    Template,
    LocalModel,
    CloudModel,
    /// The user's own signed-in Claude Code tool.
    ClaudeCode,
    /// The user's own signed-in Codex tool.
    Codex,
    /// The user's own signed-in Google Antigravity tool (`agy`).
    Antigravity,
}

/// Invariant: the only accepted value is `"deny"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DefaultEffect {
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct PolicyRule {
    pub id: String,
    pub contract_id: String,
    pub effect: Effect,
    pub action_kind: ActionKind,
    pub resource: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub description: Option<String>,
    pub enabled: bool,
}

/// Input shape for `create_contract` and `validate_contract`: a PolicyRule without backend-assigned fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct PolicyRuleInput {
    pub effect: Effect,
    pub action_kind: ActionKind,
    pub resource: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub description: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct SecurityContract {
    pub id: String,
    pub agent_id: String,
    pub name: String,
    pub status: ContractStatus,
    pub default_effect: DefaultEffect,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub intent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub proposal_source: Option<ProposalSource>,
    pub rules: Vec<PolicyRule>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub approved_at: Option<String>,
    pub provenance: Provenance,
    pub created_at: String,
    pub updated_at: String,
}
