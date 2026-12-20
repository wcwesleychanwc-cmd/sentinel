//! Session state machine tests, driven through the public API. Synthetic fixtures only.

use sentinel_sessions::{SessionError, SessionRegistry};
use sentinel_types::{
    EnforcementStatus, ErrorCode, Platform, ProtectedSession, Provenance, SessionState,
};

use SessionState::*;

const SESSION: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const SESSION_B: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const SESSION_C: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0C";
const SESSION_D: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0D";
const SESSION_E: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0E";
const CONTRACT: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const OTHER_CONTRACT: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const T0: &str = "2026-12-20T14:03:00Z";
const T1: &str = "2026-12-20T14:04:00Z";
const T2: &str = "2026-12-20T14:05:00Z";
const T3: &str = "2026-12-20T14:06:00Z";

const ALL: [SessionState; 6] = [Created, Starting, Active, Stopping, Stopped, Failed];

/// The complete allowed set, copied from INTERFACES.md. Everything else must be rejected.
const ALLOWED: [(SessionState, SessionState); 7] = [
    (Created, Starting),
    (Starting, Active),
    (Starting, Failed),
    (Active, Stopping),
    (Active, Failed),
    (Stopping, Stopped),
    (Stopping, Failed),
];

fn session(id: &str, contract: &str) -> ProtectedSession {
    ProtectedSession {
        id: id.to_owned(),
        agent_id: "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A".to_owned(),
        contract_id: contract.to_owned(),
        state: Created,
        enforcement_level: EnforcementStatus::Advisory,
        platform: Platform::Macos,
        workspace_root: "/synthetic/workspace".to_owned(),
        started_at: None,
        stopped_at: None,
        error: None,
        provenance: Provenance::Mock,
    }
}

/// Adds a session and walks it to `state` along allowed transitions.
fn add_at(reg: &mut SessionRegistry, id: &str, contract: &str, state: SessionState) {
    let path: &[SessionState] = match state {
        Created => &[],
        Starting => &[Starting],
        Active => &[Starting, Active],
        Stopping => &[Starting, Active, Stopping],
        Stopped => &[Starting, Active, Stopping, Stopped],
        Failed => &[Starting, Failed],
    };
    reg.create(session(id, contract)).expect("create");
    for step in path {
        reg.transition(id, *step, T0).expect("path step is allowed");
    }
    assert_eq!(reg.get(id).expect("exists").state, state);
}

fn registry_at(state: SessionState) -> SessionRegistry {
    let mut reg = SessionRegistry::default();
    add_at(&mut reg, SESSION, CONTRACT, state);
    reg
}

#[test]
fn every_allowed_transition_succeeds() {
    for (from, to) in ALLOWED {
        let mut reg = registry_at(from);
        let moved = reg.transition(SESSION, to, T1).expect("allowed").state;
        assert_eq!(moved, to, "{from:?} -> {to:?}");
    }
}

#[test]
fn every_pair_matches_the_table() {
    for from in ALL {
        for to in ALL {
            let mut reg = registry_at(from);
            let result = reg.transition(SESSION, to, T1).map(|s| s.state);
            if ALLOWED.contains(&(from, to)) {
                assert_eq!(result, Ok(to), "{from:?} -> {to:?} should be allowed");
            } else {
                assert_eq!(
                    result,
                    Err(SessionError::InvalidTransition { from, to }),
                    "{from:?} -> {to:?} should be rejected"
                );
                assert_eq!(reg.get(SESSION).expect("exists").state, from);
            }
        }
    }
}

#[test]
fn terminal_states_have_no_outgoing_transitions() {
    for terminal in [Stopped, Failed] {
        for to in ALL {
            let mut reg = registry_at(terminal);
            assert!(
                reg.transition(SESSION, to, T1).is_err(),
                "{terminal:?} -> {to:?}"
            );
            assert_eq!(reg.get(SESSION).expect("exists").state, terminal);
        }
    }
}

#[test]
fn stop_for_contract_stops_only_active_sessions_of_that_contract() {
    let mut reg = SessionRegistry::default();
    add_at(&mut reg, SESSION, CONTRACT, Active);
    add_at(&mut reg, SESSION_B, CONTRACT, Stopped);
    add_at(&mut reg, SESSION_C, CONTRACT, Failed);
    add_at(&mut reg, SESSION_D, OTHER_CONTRACT, Active);
    add_at(&mut reg, SESSION_E, CONTRACT, Starting);
    let terminal_before = reg.get(SESSION_B).expect("exists").clone();

    let stopped = reg.stop_for_contract(CONTRACT, T1);

    assert_eq!(stopped, vec![SESSION.to_owned()]);
    assert_eq!(reg.get(SESSION).expect("exists").state, Stopping);
    assert_eq!(reg.get(SESSION_B), Some(&terminal_before));
    assert_eq!(reg.get(SESSION_C).expect("exists").state, Failed);
    assert_eq!(reg.get(SESSION_D).expect("exists").state, Active);
    assert_eq!(reg.get(SESSION_E).expect("exists").state, Starting);
}

#[test]
fn active_for_returns_only_active_sessions() {
    for state in ALL {
        let reg = registry_at(state);
        assert_eq!(
            reg.active_for(SESSION).is_some(),
            state == Active,
            "{state:?}"
        );
    }
    assert!(registry_at(Active).active_for("ses_missing").is_none());
}

#[test]
fn duplicate_id_is_rejected_and_first_session_kept() {
    let mut reg = registry_at(Active);
    let mut second = session(SESSION, OTHER_CONTRACT);
    second.state = Created;
    assert_eq!(reg.create(second), Err(SessionError::Duplicate));
    let kept = reg.get(SESSION).expect("exists");
    assert_eq!(kept.state, Active);
    assert_eq!(kept.contract_id, CONTRACT);
}

#[test]
fn create_requires_created_state() {
    let mut reg = SessionRegistry::default();
    let mut active = session(SESSION, CONTRACT);
    active.state = Active;
    assert_eq!(
        reg.create(active),
        Err(SessionError::InvalidTransition {
            from: Active,
            to: Created
        })
    );
    assert!(reg.get(SESSION).is_none());
}

#[test]
fn unknown_id_is_not_found() {
    let mut reg = SessionRegistry::default();
    assert_eq!(
        reg.transition(SESSION, Starting, T0).map(|s| s.state),
        Err(SessionError::NotFound)
    );
    assert!(reg.get(SESSION).is_none());
}

#[test]
fn timestamps_follow_the_state() {
    let mut reg = SessionRegistry::default();
    reg.create(session(SESSION, CONTRACT)).expect("create");
    reg.transition(SESSION, Starting, T0).expect("starting");
    let s = reg.get(SESSION).expect("exists");
    assert_eq!(
        (s.started_at.as_deref(), s.stopped_at.as_deref()),
        (None, None)
    );

    reg.transition(SESSION, Active, T1).expect("active");
    reg.transition(SESSION, Stopping, T2).expect("stopping");
    let s = reg.get(SESSION).expect("exists");
    assert_eq!(s.started_at.as_deref(), Some(T1));
    assert_eq!(s.stopped_at, None);

    reg.transition(SESSION, Stopped, T3).expect("stopped");
    let s = reg.get(SESSION).expect("exists");
    assert_eq!(s.started_at.as_deref(), Some(T1));
    assert_eq!(s.stopped_at.as_deref(), Some(T3));
    assert_eq!(s.provenance, Provenance::Mock);
}

#[test]
fn failed_sets_stopped_at_and_keeps_provenance() {
    let mut reg = registry_at(Active);
    reg.transition(SESSION, Failed, T2).expect("failed");
    let s = reg.get(SESSION).expect("exists");
    assert_eq!(s.stopped_at.as_deref(), Some(T2));
    assert_eq!(s.provenance, Provenance::Mock);
}

#[test]
fn error_codes_map_to_wire_codes() {
    assert_eq!(SessionError::NotFound.code(), ErrorCode::NotFound);
    assert_eq!(SessionError::Duplicate.code(), ErrorCode::Conflict);
    assert_eq!(
        SessionError::InvalidTransition {
            from: Active,
            to: Created
        }
        .code(),
        ErrorCode::SessionStateInvalid
    );
}
