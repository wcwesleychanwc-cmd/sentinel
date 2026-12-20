use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::Provenance;
use crate::local_model::ModelAuthority;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CloudProvider {
    Anthropic,
    Openai,
    Gemini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CloudModelState {
    Disabled,
    KeyMissing,
    Ready,
    Unreachable,
    Error,
}

/// Never carries the API key. The key is write-only and lives in the OS keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct CloudModelStatus {
    pub provider: CloudProvider,
    pub state: CloudModelState,
    pub key_configured: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub model_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[ts(optional)]
    pub consented_at: Option<String>,
    pub authority: ModelAuthority,
    pub last_checked_at: String,
    pub provenance: Provenance,
}
