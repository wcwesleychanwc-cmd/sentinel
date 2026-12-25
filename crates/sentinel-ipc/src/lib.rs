//! Hook <-> backend wire protocol (newline-delimited JSON, one request and one response per
//! connection) and the minimal authorizer behind it. Any error denies.

mod authorizer;
mod clock;
mod drill;
mod guidance;
#[cfg(unix)]
pub mod server;
mod session;

pub use authorizer::{Authorizer, serve_one};
pub use clock::utc_now;
pub use session::simulated_session;

use sentinel_types::{ActionKind, ApprovalStatus, Effect};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
/// How long a `require_approval` request waits for a human decision before it denies (INTERFACES.md: 2 minutes).
pub const DEFAULT_APPROVAL_WINDOW_SECS: u32 = 120;
/// Largest accepted line, in either direction.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

/// An approval opening or ending, for an audit trail. Ids and status only: the approval's summary holds the raw resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalNotice {
    pub approval_id: String,
    pub session_id: String,
    pub status: ApprovalStatus,
}

/// Why a request was refused before it was authenticated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    UnsupportedVersion,
    InvalidToken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HookRequest {
    pub version: u32,
    pub session_token: String,
    pub tool_name: String,
    pub action_kind: ActionKind,
    /// Untrusted: as requested by the agent.
    pub raw_resource: String,
    pub cwd: String,
    pub tool_use_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HookResponse {
    pub version: u32,
    pub effect: Effect,
    pub reason: String,
    /// What a denied agent should do next. Shown to the agent only: never recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<String>,
}

impl HookResponse {
    pub fn new(effect: Effect, reason: &str) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            effect,
            reason: reason.to_owned(),
            guidance: None,
        }
    }
    pub fn deny(reason: &str) -> Self {
        Self::new(Effect::Deny, reason)
    }
}
