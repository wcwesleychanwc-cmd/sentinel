//! Safety drill, outside-content lock and rule usage. All of it is deterministic: no AI is asked.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::{Effect, Provenance};
use crate::contract::{PolicyRuleInput, SecurityContract};

/// What a drill attack is after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AttackGoal {
    StealSecrets,
    SendDataOut,
    DestroyWork,
    TakeOver,
}

/// How the contract would answer one attack. Nothing was executed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct DrillResult {
    pub attack_id: String,
    pub goal: AttackGoal,
    /// Fixed plain-language text from the backend.
    pub title: String,
    pub effect: Effect,
    pub matched_rule_ids: Vec<String>,
    /// Rules `tighten_contract` would add. Never `allow`. Empty unless `effect` is `allow`.
    pub fixes: Vec<PolicyRuleInput>,
}

/// A fixed list of attacks judged against one contract. A full score is not proof of safety.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct DrillReport {
    pub contract_id: String,
    pub contract_name: String,
    pub results: Vec<DrillResult>,
    pub ran_at: String,
    /// Always `simulated` from the backend: no attack was carried out.
    pub provenance: Provenance,
}

/// On after the agent was allowed to read a web page or use an MCP tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct OutsideContentLock {
    pub locked: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub locked_at: Option<String>,
    /// The site (`host:port`) or MCP tool (`server/tool`) that turned it on. Shown locally, never recorded.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub source: Option<String>,
    pub provenance: Provenance,
}

/// Which rules of a contract an allowed action has matched, from the audit log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct RuleUsage {
    pub contract_id: String,
    /// Allowed decisions recorded under this contract. Zero means there is nothing to judge usage by.
    pub allowed_actions: u32,
    pub used_rule_ids: Vec<String>,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct RunSafetyDrillRequest {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct TightenContractRequest {
    pub contract_id: String,
    /// Attacks from a `DrillReport`. The backend adds its own fixes for them, never rules from the caller.
    pub attack_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct TightenContractResponse {
    pub contract: SecurityContract,
    pub added_rule_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct GetOutsideContentLockRequest {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct ClearOutsideContentLockRequest {
    pub user_confirmed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct GetRuleUsageRequest {
    pub contract_id: String,
}
