//! ProtectedSession lifecycle for SENTINEL. Pure in-memory state machine: no clock, no I/O.
//! Transitions follow the ProtectedSession state machine in INTERFACES.md.

use std::collections::BTreeMap;

use sentinel_types::{ErrorCode, ProtectedSession, SessionState};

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
}

impl SessionError {
    /// Wire error code for this failure (INTERFACES.md error codes).
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NotFound => ErrorCode::NotFound,
            Self::Duplicate => ErrorCode::Conflict,
            Self::InvalidTransition { .. } => ErrorCode::SessionStateInvalid,
        }
    }
}

/// In-memory sessions keyed by id. Sessions are never removed.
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
    pub fn transition(
        &mut self,
        id: &str,
        to: SessionState,
        now: &str,
    ) -> Result<&ProtectedSession, SessionError> {
        let session = self.sessions.get_mut(id).ok_or(SessionError::NotFound)?;
        apply(session, to, now)?;
        Ok(session)
    }

    /// Revoking a whole contract stops its active sessions (INTERFACES.md). Returns their ids.
    /// shortcut: created and starting sessions are left alone because the table has no path from them to stopping; a starting session of a revoked contract can still activate. Upgrade once the failed-start path is decided.
    pub fn stop_for_contract(&mut self, contract_id: &str, now: &str) -> Vec<String> {
        let mut stopped = Vec::new();
        for session in self.sessions.values_mut() {
            // Stopping is reachable only from Active, so this selects exactly the active sessions.
            if session.contract_id == contract_id
                && apply(session, SessionState::Stopping, now).is_ok()
            {
                stopped.push(session.id.clone());
            }
        }
        stopped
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
