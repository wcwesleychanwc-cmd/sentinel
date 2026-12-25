use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::common::Provenance;

/// A provider command-line tool that uses the user's own subscription sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AiAccountProvider {
    ClaudeCode,
    Codex,
    Antigravity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AiAccountState {
    NotInstalled,
    SignedOut,
    Ready,
    Error,
}

/// Never carries account details (email, organisation, plan) or credentials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[ts(export)]
pub struct AiAccountStatus {
    pub provider: AiAccountProvider,
    pub state: AiAccountState,
    pub last_checked_at: String,
    pub provenance: Provenance,
}
