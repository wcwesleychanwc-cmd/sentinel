//! ProtectedSession lifecycle for SENTINEL. Pure in-memory state machine: no clock, no I/O.
//! Transitions follow the ProtectedSession state machine in INTERFACES.md.

use std::collections::BTreeMap;

use sentinel_types::{
    ContractStatus, EnforcementStatus, ErrorCode, ErrorEnvelope, ProtectedSession,
    SecurityContract, SessionState,
};

mod approvals;
mod redact;

pub use approvals::{ApprovalError, ApprovalQueue};
pub use redact::redact_secrets;

/// The allowed transitions, exactly as INTERFACES.md lists them. Anything else is rejected.
/// Both matches are exhaustive, so adding a state breaks the build until its rules are written.
fn allowed(from: SessionState, to: SessionState) -> bool {
    use SessionState::*;
    match from {
        Created => match to {
            Starting => true,
            Created | Active | Stopping | Stopped | Failed => false,
        },
        Starting => match to {
            Active | Failed => true,
            Created | Starting | Stopping | Stopped => false,
        },
        Active => match to {
            Stopping | Failed => true,
            Created | Starting | Active | Stopped => false,
        },
        Stopping => match to {
            Stopped | Failed => true,
            Created | Starting | Active | Stopping => false,
        },
        Stopped | Failed => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionError {
    NotFound,
    Duplicate,
    InvalidTransition {
        from: SessionState,
        to: SessionState,
    },
    ContractNotActive,
}

impl SessionError {
    /// Wire error code for this failure (INTERFACES.md error codes).
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NotFound => ErrorCode::NotFound,
            Self::Duplicate => ErrorCode::Conflict,
            Self::InvalidTransition { .. } => ErrorCode::SessionStateInvalid,
            Self::ContractNotActive => ErrorCode::ContractInvalid,
        }
    }
}

/// In-memory sessions keyed by id.
#[derive(Debug, Default)]
pub struct SessionRegistry {
    sessions: BTreeMap<String, ProtectedSession>,
}

impl SessionRegistry {
    /// Adds a session. Its id must be new and its state must be `created`.
    pub fn create(&mut self, session: ProtectedSession) -> Result<(), SessionError> {
        if self.sessions.contains_key(&session.id) {
            return Err(SessionError::Duplicate);
        }
        if session.state != SessionState::Created {
            return Err(SessionError::InvalidTransition {
                from: session.state,
                to: SessionState::Created,
            });
        }
        self.sessions.insert(session.id.clone(), session);
        Ok(())
    }

    /// Moves a session to `to` if the table allows it. A rejected move changes nothing.
    /// `Starting` and `Active` are rejected here because they need a contract check: use `begin`
    /// and `activate`. `Failed` is rejected because a failed session must carry an error: use `fail`.
    pub fn transition(
        &mut self,
        id: &str,
        to: SessionState,
        now: &str,
    ) -> Result<&ProtectedSession, SessionError> {
        let session = self.sessions.get_mut(id).ok_or(SessionError::NotFound)?;
        if matches!(
            to,
            SessionState::Starting | SessionState::Active | SessionState::Failed
        ) {
            return Err(SessionError::InvalidTransition {
                from: session.state,
                to,
            });
        }
        apply(session, to, now)?;
        Ok(session)
    }

    /// Starts a `created` session. The contract must be active and match the session's contract
    /// and agent. On failure the session stays `created`, because `created` has no exit except `starting`.
    pub fn begin(
        &mut self,
        id: &str,
        contract: &SecurityContract,
        now: &str,
    ) -> Result<&ProtectedSession, SessionError> {
        let session = self.sessions.get_mut(id).ok_or(SessionError::NotFound)?;
        if !allowed(session.state, SessionState::Starting) {
            return Err(SessionError::InvalidTransition {
                from: session.state,
                to: SessionState::Starting,
            });
        }
        check_contract(session, contract)?;
        apply(session, SessionState::Starting, now)?;
        Ok(session)
    }

    /// Sets how strongly a `starting` session is held. Refused in any other state.
    pub fn set_enforcement(
        &mut self,
        id: &str,
        level: EnforcementStatus,
    ) -> Result<&ProtectedSession, SessionError> {
        let session = self.sessions.get_mut(id).ok_or(SessionError::NotFound)?;
        if session.state != SessionState::Starting {
            return Err(SessionError::InvalidTransition {
                from: session.state,
                to: session.state,
            });
        }
        session.enforcement_level = level;
        Ok(session)
    }

    /// Activates a `starting` session. The contract check runs the same way as in `begin`.
    /// If it fails, the session is failed with `contract_invalid`, so it never stays `starting` under a dead contract.
    pub fn activate(
        &mut self,
        id: &str,
        contract: &SecurityContract,
        now: &str,
    ) -> Result<&ProtectedSession, SessionError> {
        let session = self.sessions.get_mut(id).ok_or(SessionError::NotFound)?;
        if !allowed(session.state, SessionState::Active) {
            return Err(SessionError::InvalidTransition {
                from: session.state,
                to: SessionState::Active,
            });
        }
        // Only `starting` gets here, and `starting` may fail, so this fail is always allowed.
        if let Err(error) = check_contract(session, contract) {
            let envelope = ErrorEnvelope {
                code: ErrorCode::ContractInvalid,
                message: "Contract is not active.".to_owned(),
                details: None,
            };
            fail_session(session, envelope, now)?;
            return Err(error);
        }
        apply(session, SessionState::Active, now)?;
        Ok(session)
    }

    /// Fails a session and records why. Allowed only where the table permits `failed`.
    pub fn fail(
        &mut self,
        id: &str,
        error: ErrorEnvelope,
        now: &str,
    ) -> Result<&ProtectedSession, SessionError> {
        let session = self.sessions.get_mut(id).ok_or(SessionError::NotFound)?;
        fail_session(session, error, now)?;
        Ok(session)
    }

    /// Revoking a whole contract stops its active sessions and fails its starting sessions
    /// (INTERFACES.md). Returns the ids of every session it changed.
    /// Created sessions are left in place. `begin` refuses to start them while their contract is not active.
    pub fn stop_for_contract(&mut self, contract_id: &str, now: &str) -> Vec<String> {
        let mut changed = Vec::new();
        for session in self.sessions.values_mut() {
            if session.contract_id != contract_id {
                continue;
            }
            let moved = match session.state {
                SessionState::Active => apply(session, SessionState::Stopping, now).is_ok(),
                SessionState::Starting => {
                    let error = ErrorEnvelope {
                        code: ErrorCode::ContractInvalid,
                        message: "Contract was revoked.".to_owned(),
                        details: None,
                    };
                    fail_session(session, error, now).is_ok()
                }
                _ => false,
            };
            if moved {
                changed.push(session.id.clone());
            }
        }
        changed
    }

    /// Forgets a finished session, to bound the history. Any other session stays.
    pub fn remove(&mut self, id: &str) {
        if self
            .sessions
            .get(id)
            .is_some_and(|s| matches!(s.state, SessionState::Stopped | SessionState::Failed))
        {
            self.sessions.remove(id);
        }
    }

    pub fn get(&self, id: &str) -> Option<&ProtectedSession> {
        self.sessions.get(id)
    }

    /// Returns the session only while it is `active`.
    pub fn active_for(&self, session_id: &str) -> Option<&ProtectedSession> {
        self.get(session_id)
            .filter(|session| session.state == SessionState::Active)
    }
}

/// The only place a state changes. Checks the table, then sets the timestamp for the new state.
fn apply(session: &mut ProtectedSession, to: SessionState, now: &str) -> Result<(), SessionError> {
    if !allowed(session.state, to) {
        return Err(SessionError::InvalidTransition {
            from: session.state,
            to,
        });
    }
    session.state = to;
    match to {
        SessionState::Active => session.started_at = Some(now.to_owned()),
        SessionState::Stopped | SessionState::Failed => session.stopped_at = Some(now.to_owned()),
        SessionState::Created | SessionState::Starting | SessionState::Stopping => {}
    }
    Ok(())
}

/// A session runs only under the contract it was created with, for the same agent, while that contract is active.
fn check_contract(
    session: &ProtectedSession,
    contract: &SecurityContract,
) -> Result<(), SessionError> {
    if contract.status == ContractStatus::Active
        && contract.id == session.contract_id
        && contract.agent_id == session.agent_id
    {
        Ok(())
    } else {
        Err(SessionError::ContractNotActive)
    }
}

/// Moves a session to `failed` and records the error. The table is checked first, so a rejection changes nothing.
fn fail_session(
    session: &mut ProtectedSession,
    error: ErrorEnvelope,
    now: &str,
) -> Result<(), SessionError> {
    apply(session, SessionState::Failed, now)?;
    session.error = Some(error);
    Ok(())
}
