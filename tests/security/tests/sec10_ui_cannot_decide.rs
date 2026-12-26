//! SEC-10 (threat T10): no operation accepts a PolicyDecision, a capability change or a `verified`
//! flag. Every request type on the UI boundary, and the hook wire types, reject such fields
//! (`deny_unknown_fields`), at the top level and nested in rules. Each type first parses its
//! valid baseline, so a rejection is about the extra field.
//!
//! Deeper tests: `crates/sentinel-types/tests/wire.rs` (`operation_shapes_reject_unknown_fields`,
//! `fail_closed_unknown_struct_field_rejected`). Not covered: a Tauri command boundary (no Tauri backend yet).
#![cfg(unix)]

use sentinel_ipc::{HookRequest, HookResponse};
use sentinel_types::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Fields a UI could try to smuggle in to decide something.
fn forged_fields() -> Vec<(&'static str, Value)> {
    let decision = json!({"id": "dec_1", "actionId": "act_1", "effect": "allow", "reasonCode": "explicit_allow",
        "reason": "x", "matchedRuleIds": [], "evaluatorVersion": "x", "decidedAt": "2026-12-20T00:00:00Z"});
    vec![
        ("policyDecision", decision.clone()),
        ("decision", decision),
        ("effect", json!("allow")),
        ("reasonCode", json!("explicit_allow")),
        ("verified", json!(true)),
        ("enforced", json!(true)),
        ("enforcementLevel", json!("enforced")),
        ("status", json!("enforced")),
        (
            "capabilities",
            json!([{"name": "approval_gate", "status": "enforced", "verified": true}]),
        ),
        (
            "capability",
            json!({"name": "approval_gate", "status": "enforced", "verified": true}),
        ),
        ("evidenceRef", json!("evd_1")),
        ("approved", json!(true)),
        ("approvedAt", json!("2026-12-20T00:00:00Z")),
        ("resolution", json!("approve")),
        ("provenance", json!("real")),
        ("sessionToken", json!("tok")),
    ]
}

/// The baseline parses, and each forged field alone makes it fail. A baseline that already has the
/// field (a legitimate one) is skipped for that field.
#[track_caller]
fn rejects_forged<T: DeserializeOwned>(name: &str, baseline: Value) {
    serde_json::from_value::<T>(baseline.clone())
        .unwrap_or_else(|e| panic!("{name}: baseline must parse: {e}"));
    for (field, value) in forged_fields() {
        if baseline.get(field).is_some() {
            continue;
        }
        let mut v = baseline.clone();
        v[field] = value;
        assert!(
            serde_json::from_value::<T>(v).is_err(),
            "{name} accepted forged field {field}"
        );
    }
}

const A: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const C: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const S: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";

/// SEC-10 / T10: every operation request type rejects forged decision, capability and verified fields.
#[test]
fn sec10_operation_requests_reject_forged_fields() {
    rejects_forged::<GetAppStatusRequest>("GetAppStatusRequest", json!({}));
    rejects_forged::<RegisterAgentRequest>(
        "RegisterAgentRequest",
        json!({"kind": "claude_code", "displayName": "x"}),
    );
    rejects_forged::<ListAgentsRequest>("ListAgentsRequest", json!({}));
    rejects_forged::<CreateContractRequest>(
        "CreateContractRequest",
        json!({"agentId": A, "name": "x", "rules": [], "userConfirmed": true}),
    );
    rejects_forged::<ValidateContractRequest>(
        "ValidateContractRequest",
        json!({"agentId": A, "name": "x", "rules": []}),
    );
    rejects_forged::<GenerateProposedContractRequest>(
        "GenerateProposedContractRequest",
        json!({"agentId": A, "intent": "x"}),
    );
    rejects_forged::<CalculatePermissionDiffRequest>(
        "CalculatePermissionDiffRequest",
        json!({"targetContractId": C}),
    );
    rejects_forged::<StartSessionRequest>(
        "StartSessionRequest",
        json!({"agentId": A, "contractId": C, "workspaceRoot": "/w"}),
    );
    rejects_forged::<StopSessionRequest>("StopSessionRequest", json!({"sessionId": S}));
    rejects_forged::<ListSessionsRequest>("ListSessionsRequest", json!({}));
    rejects_forged::<GetWorkspaceRequest>("GetWorkspaceRequest", json!({}));
    rejects_forged::<SetWorkspaceRequest>("SetWorkspaceRequest", json!({"workspaceRoot": "/ws"}));
    rejects_forged::<ListContractsRequest>("ListContractsRequest", json!({}));
    rejects_forged::<ListApprovalsRequest>("ListApprovalsRequest", json!({}));
    rejects_forged::<ResolveApprovalRequest>(
        "ResolveApprovalRequest",
        json!({"approvalId": "apr_1", "resolution": "approve"}),
    );
    rejects_forged::<RevokePermissionsRequest>(
        "RevokePermissionsRequest",
        json!({"contractId": C}),
    );
    rejects_forged::<SubscribeEventsRequest>("SubscribeEventsRequest", json!({}));
    rejects_forged::<GetAuditHistoryRequest>("GetAuditHistoryRequest", json!({}));
    rejects_forged::<ExportEvidenceReportRequest>(
        "ExportEvidenceReportRequest",
        json!({"format": "markdown"}),
    );
    rejects_forged::<ConfigureLocalModelRequest>(
        "ConfigureLocalModelRequest",
        json!({"enabled": false}),
    );
    rejects_forged::<GetLocalModelStatusRequest>("GetLocalModelStatusRequest", json!({}));
    rejects_forged::<ConfigureCloudModelRequest>(
        "ConfigureCloudModelRequest",
        json!({"provider": "anthropic", "enabled": false, "consentToSendIntent": false}),
    );
    rejects_forged::<GetCloudModelStatusRequest>("GetCloudModelStatusRequest", json!({}));
    rejects_forged::<ClearCloudKeyRequest>(
        "ClearCloudKeyRequest",
        json!({"provider": "anthropic"}),
    );
}

/// SEC-10 / T10: a rule inside a contract request cannot carry a verified flag or a decision either.
#[test]
fn sec10_rules_inside_requests_reject_forged_fields() {
    let rule =
        json!({"effect": "allow", "actionKind": "shell_exec", "resource": "ls", "enabled": true});
    serde_json::from_value::<PolicyRuleInput>(rule.clone()).expect("baseline rule");
    for (field, value) in forged_fields() {
        if rule.get(field).is_some() {
            continue;
        }
        let mut r = rule.clone();
        r[field] = value;
        assert!(
            serde_json::from_value::<PolicyRuleInput>(r.clone()).is_err(),
            "rule accepted {field}"
        );
        let req = json!({"agentId": A, "name": "x", "rules": [r]});
        assert!(
            serde_json::from_value::<ValidateContractRequest>(req).is_err(),
            "request with rule + {field}"
        );
    }
}

/// SEC-10 / T10: the hook wire types (the other boundary the agent can reach) reject them too.
#[test]
fn sec10_hook_wire_types_reject_forged_fields() {
    let req = json!({"version": 1, "sessionToken": "t", "toolName": "Read", "actionKind": "file_read",
                     "rawResource": "/x", "cwd": "/", "toolUseId": "u"});
    rejects_forged::<HookRequest>("HookRequest", req);
    let resp = json!({"version": 1, "effect": "deny", "reason": "x"});
    rejects_forged::<HookResponse>("HookResponse", resp);
}

/// SEC-10 / T10: `resolution` accepts exactly `approve` and `deny`; anything that smells like a decision is rejected.
#[test]
fn sec10_resolution_values_are_closed() {
    for ok in ["approve", "deny"] {
        assert!(
            serde_json::from_value::<ResolveApprovalRequest>(
                json!({"approvalId": "a", "resolution": ok})
            )
            .is_ok()
        );
    }
    for bad in [
        "allow", "APPROVE", "approved", "verified", "enforced", "", "approve ", "yes",
    ] {
        assert!(
            serde_json::from_value::<ResolveApprovalRequest>(
                json!({"approvalId": "a", "resolution": bad})
            )
            .is_err(),
            "{bad:?}"
        );
    }
    for bad in [json!(true), json!(1), json!(null), json!(["approve"])] {
        assert!(
            serde_json::from_value::<ResolveApprovalRequest>(
                json!({"approvalId": "a", "resolution": bad})
            )
            .is_err()
        );
    }
}
