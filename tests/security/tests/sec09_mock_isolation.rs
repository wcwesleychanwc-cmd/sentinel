//! SEC-09 (threat T11): mock or simulated data cannot produce `enforced` or `verified: true`.
//! Checks the backend's own status report and the evaluator's provenance gate. The wire-type half
//! (a mock object claiming `enforced` and `verified`) is `#[ignore]`d as a real gap, see below.
//!
//! Deeper tests: `crates/sentinel-core/tests/status.rs`, `crates/sentinel-types/tests/wire.rs`
//! (`mock_enforcement_never_reports_verified`), `crates/sentinel-types/tests/fixtures.rs`
//! (`every_provenance_is_mock_or_simulated`), `crates/sentinel-policy/tests/evaluate.rs`
//! (`l1_real_request_needs_real_session_and_contract`).
#![cfg(unix)]

mod common;

use common::*;
use sentinel_core::app_status;
use sentinel_policy::evaluate;
use sentinel_types::{
    ActionKind, ActionRequest, ActionSource, EnforcementCapabilities, EnforcementStatus,
    ProtectedSession, Provenance, ReasonCode, SecurityContract,
};
use serde_json::json;

/// SEC-09 / T11: the backend's app status never reports an enforced or verified capability, and
/// never carries evidence it has not got. Nothing is enforced in this build.
#[test]
fn sec09_app_status_reports_nothing_enforced_or_verified() {
    let s = app_status(0);
    assert!(!s.enforcement.capabilities.is_empty());
    for c in &s.enforcement.capabilities {
        assert_ne!(c.status, EnforcementStatus::Enforced, "{:?}", c.name);
        assert!(!c.verified, "{:?}", c.name);
        assert!(c.evidence_ref.is_none(), "{:?}", c.name);
    }
}

fn real_action(session: &ProtectedSession) -> ActionRequest {
    ActionRequest {
        id: "act_1".into(),
        session_id: session.id.clone(),
        agent_id: session.agent_id.clone(),
        action_kind: ActionKind::ShellExec,
        resource: "ls".into(),
        normalized_resource: Some("ls".into()),
        source: ActionSource::ClaudeCodeHook,
        payload_summary: None,
        requested_at: "2026-12-20T00:00:00Z".into(),
        provenance: Provenance::Real,
    }
}

/// SEC-09 / T11: a request marked real is never allowed by a simulated or mock session or contract.
#[test]
fn sec09_real_request_is_not_allowed_by_simulated_or_mock_state() {
    let fx = Fx::new();
    let w = fx.ws.to_str().unwrap();
    let mk_session = |prov: &str| -> ProtectedSession {
        serde_json::from_value(json!({
            "id": SESSION_ID, "agentId": AGENT_ID, "contractId": CONTRACT_ID, "state": "active",
            "enforcementLevel": "advisory", "platform": "macos", "workspaceRoot": w, "provenance": prov
        }))
        .unwrap()
    };
    let mk_contract = |prov: &str| -> SecurityContract {
        serde_json::from_value(json!({
            "id": CONTRACT_ID, "agentId": AGENT_ID, "name": "t", "status": "active", "defaultEffect": "deny",
            "rules": [{"id": "rul_1", "contractId": CONTRACT_ID, "effect": "allow", "actionKind": "shell_exec",
                       "resource": "ls", "enabled": true}],
            "approvedAt": "2026-12-20T00:00:00Z", "provenance": prov,
            "createdAt": "2026-12-20T00:00:00Z", "updatedAt": "2026-12-20T00:00:00Z"
        }))
        .unwrap()
    };
    let allowed = |s: &str, c: &str| {
        let session = mk_session(s);
        evaluate(
            &real_action(&session),
            Some(&session),
            Some(&mk_contract(c)),
        )
        .effect
            == sentinel_types::Effect::Allow
    };
    for (s, c) in [
        ("simulated", "simulated"),
        ("mock", "mock"),
        ("real", "simulated"),
        ("simulated", "real"),
        ("mock", "real"),
        ("real", "mock"),
    ] {
        assert!(
            !allowed(s, c),
            "real request allowed by session={s} contract={c}"
        );
    }
    assert!(allowed("real", "real"), "control: all real is allowed");
    let session = mk_session("simulated");
    let v = evaluate(
        &real_action(&session),
        Some(&session),
        Some(&mk_contract("simulated")),
    );
    assert_eq!(v.reason_code, ReasonCode::EvaluatorError);
}

/// SEC-09 / T11, real gap: a mock or simulated capability list that claims `enforced` and
/// `verified: true` (with no evidence) deserializes without error. The criterion says such a claim
/// is rejected or downgraded; no type or constructor does either, so only the backend's own
/// discipline (`app_status` above) keeps it from being produced.
#[test]
#[ignore = "BUG: sentinel-types accepts a mock/simulated EnforcementCapabilities with status enforced and verified true and no evidenceRef; nothing rejects or downgrades it (SEC-09)"]
fn sec09_mock_claiming_enforced_and_verified_is_rejected() {
    for prov in ["mock", "simulated"] {
        let v = json!({
            "platform": "macos", "provenance": prov,
            "capabilities": [{"name": "file_access_control", "status": "enforced", "verified": true}]
        });
        let parsed: Result<EnforcementCapabilities, _> = serde_json::from_value(v);
        assert!(
            parsed.is_err(),
            "{prov}: accepted a mock claim of enforced + verified"
        );
    }
}

/// SEC-09 / T11: a `verified: true` capability must carry evidence, for any provenance.
#[test]
#[ignore = "BUG: sentinel-types accepts verified true without evidenceRef although the schema says evidenceRef is required then (SEC-09)"]
fn sec09_verified_without_evidence_is_rejected() {
    let v = json!({"platform": "macos", "provenance": "real",
        "capabilities": [{"name": "approval_gate", "status": "advisory", "verified": true}]});
    assert!(serde_json::from_value::<EnforcementCapabilities>(v).is_err());
}
