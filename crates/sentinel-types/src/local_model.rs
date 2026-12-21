use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::Provenance;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LocalModelProvider {
    Ollama,
    /// LM Studio and other OpenAI-compatible local servers. Loopback only.
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LocalModelState {
    Disabled,
    NotInstalled,
    Unreachable,
    Ready,
    Error,
}

/// Invariant: the only accepted value is `"advisory"`. Local model output never decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ModelAuthority {
    Advisory,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct LocalModelStatus {
    pub provider: LocalModelProvider,
    pub state: LocalModelState,
    /// Loopback by default.
    pub endpoint: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub model_name: Option<String>,
    pub authority: ModelAuthority,
    pub last_checked_at: String,
    pub provenance: Provenance,
}
