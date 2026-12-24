//! SEC-01 (threats T1, T13): deny by default. No matching allow rule, no approved contract, or no
//! active session means deny, at the public boundary: the real hook binary against a real
//! `Authorizer`, and `sentinel_policy::evaluate` for the exact `reasonCode`.
//!
//! The hook wire response carries a reason text, the evaluator carries the code; each reason text is
//! 1:1 with a code. Deeper tests: `crates/sentinel-policy/tests/evaluate.rs` (`sec01_*`, `session_gates`,
//! `contract_gates`, `l1_real_request_needs_real_session_and_contract`),
//! `crates/sentinel-sessions/tests/state_machine.rs`.
#![cfg(unix)]

mod common;

use common::*;
use sentinel_policy::evaluate;
use sentinel_types::{
    ActionKind, ActionRequest, ActionSource, ContractStatus, Effect, ProtectedSession, Provenance,
    ReasonCode, SecurityContract, SessionState,
};
use serde_json::json;

fn setup(f: impl FnOnce(&mut ProtectedSession, &mut SecurityContract) + 'static) -> Fx {
    Fx::with(Setup {
        tweak: Box::new(f),
        ..Setup::default()
    })
}

/// SEC-01 / T1: an action no rule allows is denied, with the "no matching allow" reason.
#[test]
fn sec01_no_matching_allow_rule_denies() {
    let fx = Fx::new();
    for (tool, input) in [
        ("Bash", json!({"command": "echo hi"})),
        ("WebFetch", json!({"url": "https://other.test/"})),
        ("mcp__other__tool", json!({})),
    ] {
        let o = fx.call(tool, input);
        assert_denied(&o, tool);
        assert!(o.stderr.contains("No rule allows this action."), "{o:?}");
    }
    assert_allowed(
        &fx.call("Read", json!({"file_path": fx.w("ok.txt")})),
        "control: allow rule exists",
    );
}

/// SEC-01 / T1: a contract with no rules at all allows nothing.
#[test]
fn sec01_empty_contract_denies_everything() {
    let fx = setup(|_, c| c.rules.clear());
    for (tool, input) in [
        ("Read", json!({"file_path": fx.w("ok.txt")})),
        ("Bash", json!({"command": "ls"})),
        ("WebFetch", json!({"url": "https://example.com/"})),
    ] {
        let o = fx.call(tool, input);
        assert_denied(&o, tool);
        assert!(o.stderr.contains("No rule allows this action."), "{o:?}");
    }
}

/// SEC-01 / T1: no active session means deny, for every session state but `active`.
#[test]
fn sec01_session_not_active_denies() {
    for state in [
        SessionState::Created,
        SessionState::Starting,
        SessionState::Stopping,
        SessionState::Stopped,
        SessionState::Failed,
    ] {
        let fx = setup(move |s, _| s.state = state);
        let o = fx.call("Read", json!({"file_path": fx.w("ok.txt")}));
        assert_denied(&o, &format!("{state:?}"));
        assert!(
            o.stderr.contains("There is no active protected session"),
            "{state:?}: {o:?}"
        );
    }
}

/// SEC-01 / T1, T13: no approved contract means deny. A contract that is not `active`, or is not the
/// session's contract, or belongs to another agent, never authorizes.
#[test]
fn sec01_no_approved_contract_denies() {
    let fx = setup(|_, c| c.status = ContractStatus::Proposed);
    let o = fx.call("Read", json!({"file_path": fx.w("ok.txt")}));
    assert_denied(&o, "proposed");
    assert!(o.stderr.contains("no approved contract"), "{o:?}");
    let fx = setup(|_, c| c.status = ContractStatus::Superseded);
    assert!(
        fx.call("Read", json!({"file_path": fx.w("ok.txt")}))
            .stderr
            .contains("no approved contract")
    );
    let fx = setup(|s, _| s.contract_id = "ctr_other".into());
    let o = fx.call("Read", json!({"file_path": fx.w("ok.txt")}));
    assert_denied(&o, "contract id mismatch");
    assert!(o.stderr.contains("no approved contract"), "{o:?}");
    let fx = setup(|_, c| c.agent_id = "agt_other".into());
    let o = fx.call("Read", json!({"file_path": fx.w("ok.txt")}));
    assert_denied(&o, "agent id mismatch");
    // Revoked: a different reason, same deny (SEC-08 itself lives in the revoke PR).
    let fx = setup(|_, c| c.status = ContractStatus::Revoked);
    assert_denied(
        &fx.call("Read", json!({"file_path": fx.w("ok.txt")})),
        "revoked",
    );
}

fn action(session: &ProtectedSession) -> ActionRequest {
    ActionRequest {
        id: "act_1".into(),
        session_id: session.id.clone(),
        agent_id: session.agent_id.clone(),
        action_kind: ActionKind::ShellExec,
        resource: "echo".into(),
        normalized_resource: Some("echo".into()),
        source: ActionSource::ClaudeCodeHook,
        payload_summary: None,
        requested_at: "2026-12-20T00:00:00Z".into(),
        provenance: Provenance::Simulated,
    }
}

/// SEC-01: the exact `reasonCode` from the evaluator for each gate.
#[test]
fn sec01_reason_codes() {
    // Borrow the synthetic session and contract from the fixture's JSON.
    let fx = Fx::new();
    let w = fx.ws.to_str().unwrap();
    let session: ProtectedSession = serde_json::from_value(json!({
        "id": SESSION_ID, "agentId": AGENT_ID, "contractId": CONTRACT_ID, "state": "active",
        "enforcementLevel": "advisory", "platform": "macos", "workspaceRoot": w, "provenance": "simulated"
    }))
    .unwrap();
    let contract: SecurityContract = serde_json::from_value(json!({
        "id": CONTRACT_ID, "agentId": AGENT_ID, "name": "t", "status": "active", "defaultEffect": "deny",
        "rules": [], "approvedAt": "2026-12-20T00:00:00Z", "provenance": "simulated",
        "createdAt": "2026-12-20T00:00:00Z", "updatedAt": "2026-12-20T00:00:00Z"
    }))
    .unwrap();
    let a = action(&session);
    let code = |s: Option<&ProtectedSession>, c: Option<&SecurityContract>| {
        let v = evaluate(&a, s, c);
        assert_eq!(v.effect, Effect::Deny);
        v.reason_code
    };
    assert_eq!(code(None, Some(&contract)), ReasonCode::SessionNotActive);
    assert_eq!(code(Some(&session), None), ReasonCode::NoApprovedContract);
    assert_eq!(
        code(Some(&session), Some(&contract)),
        ReasonCode::NoMatchingAllow
    );
    let mut stopped = session.clone();
    stopped.state = SessionState::Stopped;
    assert_eq!(
        code(Some(&stopped), Some(&contract)),
        ReasonCode::SessionNotActive
    );
    let mut proposed = contract.clone();
    proposed.status = ContractStatus::Proposed;
    assert_eq!(
        code(Some(&session), Some(&proposed)),
        ReasonCode::NoApprovedContract
    );
}

/// A denial tells the agent what it may do instead, without echoing what it asked for.
#[test]
fn sec01_a_denial_says_what_to_do_next() {
    let fx = Fx::new();
    let o = fx.call("Bash", json!({"command": "curl https://zq9marker.test"}));
    assert_denied(&o, "curl");
    assert_eq!(
        o.stderr,
        "SENTINEL denied: No rule allows this action. Retrying won't help. This contract allows these \
         commands: ls. These need the user's approval: git. For anything else, ask the user to change \
         the contract.\n"
    );
    let uncovered = fx.call("WebSearch", json!({"query": "x"}));
    assert_eq!(
        uncovered.stderr,
        "SENTINEL denied: tool is not covered by SENTINEL, retrying won't help\n"
    );
}
