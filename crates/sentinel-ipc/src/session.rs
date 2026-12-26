//! The simulated session a host uses when SENTINEL did not start the agent itself. Not Unix only: the desktop app builds on Windows.

use sentinel_types::{
    EnforcementStatus, Platform, ProtectedSession, Provenance, SecurityContract, SessionState,
};

use crate::utc_now;

const SESSION_ID: &str = "ses_01J9Z3K8V0XQ7T5R2M4NSESDEV";

/// A fixed Active session for hosts without a session lifecycle. Always `simulated`, never protection.
pub fn simulated_session(contract: &SecurityContract, workspace_root: &str) -> ProtectedSession {
    ProtectedSession {
        id: SESSION_ID.to_owned(),
        agent_id: contract.agent_id.clone(),
        contract_id: contract.id.clone(),
        state: SessionState::Active,
        enforcement_level: EnforcementStatus::Advisory,
        platform: if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(windows) {
            Platform::WindowsNative
        } else {
            Platform::Linux
        },
        workspace_root: workspace_root.to_owned(),
        started_at: Some(utc_now()),
        stopped_at: None,
        error: None,
        provenance: Provenance::Simulated,
    }
}
