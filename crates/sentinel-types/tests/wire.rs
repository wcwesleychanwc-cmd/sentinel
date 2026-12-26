//! Wire-format tests: round trips, fail-closed rejection, nullability and exact enum strings.
//! All values are synthetic.

use std::any::type_name;
use std::fmt::Debug;

use sentinel_types::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const AGENT_ID: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const CONTRACT_ID: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const SESSION_ID: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const ACTION_ID: &str = "act_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const DECISION_ID: &str = "dec_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const APPROVAL_ID: &str = "apr_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const EVENT_ID: &str = "evt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const T0: &str = "2026-12-20T14:03:22Z";

fn round_trip<T>(original: Value)
where
    T: DeserializeOwned + Serialize,
{
    let typed: T = serde_json::from_value(original.clone()).expect("literal must deserialize");
    let back = serde_json::to_value(&typed).expect("typed value must serialize");
    assert_eq!(back, original);
}

fn assert_rejected<T: DeserializeOwned + Debug>(value: Value) {
    let result = serde_json::from_value::<T>(value);
    assert!(result.is_err(), "expected rejection, got {result:?}");
}

fn assert_wire<T>(cases: &[(T, &str)])
where
    T: Serialize + DeserializeOwned + Debug + PartialEq,
{
    for (variant, wire) in cases {
        assert_eq!(
            serde_json::to_value(variant).unwrap(),
            json!(wire),
            "serialize {variant:?}"
        );
        let parsed: T = serde_json::from_value(json!(wire)).expect("wire string must parse");
        assert_eq!(&parsed, variant, "parse {wire}");
    }
}

fn enforcement_json() -> Value {
    json!({
        "platform": "macos",
        "capabilities": [
            { "name": "action_authorization", "status": "advisory", "verified": false },
            {
                "name": "approval_gate",
                "status": "advisory",
                "verified": false,
                "notes": "Synthetic"
            }
        ],
        "provenance": "mock"
    })
}

fn local_model_json() -> Value {
    json!({
        "provider": "ollama",
        "state": "not_installed",
        "endpoint": "http://127.0.0.1:11434",
        "authority": "advisory",
        "lastCheckedAt": T0,
        "provenance": "mock"
    })
}

fn cloud_model_json() -> Value {
    json!({
        "provider": "anthropic",
        "state": "ready",
        "keyConfigured": true,
        "modelName": "synthetic-model",
        "consentedAt": T0,
        "authority": "advisory",
        "lastCheckedAt": T0,
        "provenance": "mock"
    })
}

fn agent_json() -> Value {
    json!({
        "id": AGENT_ID,
        "kind": "claude_code",
        "displayName": "Synthetic agent",
        "status": "unconfigured",
        "provenance": "mock",
        "createdAt": T0,
        "updatedAt": T0
    })
}

fn policy_rule_json() -> Value {
    json!({
        "id": "rul_01J9Z3K8V0XQ7T5R2M4N6P8S0A",
        "contractId": CONTRACT_ID,
        "effect": "allow",
        "actionKind": "file_read",
        "resource": "/synthetic/workspace/**",
        "description": "Read workspace files",
        "enabled": true
    })
}

fn contract_json() -> Value {
    json!({
        "id": CONTRACT_ID,
        "agentId": AGENT_ID,
        "name": "Synthetic contract",
        "status": "active",
        "defaultEffect": "deny",
        "intent": "Synthetic intent text",
        "rules": [policy_rule_json()],
        "approvedAt": T0,
        "provenance": "mock",
        "createdAt": T0,
        "updatedAt": T0
    })
}

fn action_json() -> Value {
    json!({
        "id": ACTION_ID,
        "sessionId": SESSION_ID,
        "agentId": AGENT_ID,
        "actionKind": "shell_exec",
        "resource": "npm test",
        "normalizedResource": "npm test",
        "source": "claude_code_hook",
        "payloadSummary": "Runs test script (redacted)",
        "requestedAt": T0,
        "provenance": "mock"
    })
}

fn decision_json() -> Value {
    json!({
        "id": DECISION_ID,
        "actionId": ACTION_ID,
        "effect": "require_approval",
        "reasonCode": "approval_required",
        "reason": "Synthetic reason",
        "matchedRuleIds": ["rul_01J9Z3K8V0XQ7T5R2M4N6P8S0A"],
        "evaluatorVersion": "0.0.0-synthetic",
        "contractId": CONTRACT_ID,
        "approvalId": APPROVAL_ID,
        "decidedAt": T0,
        "provenance": "mock"
    })
}

fn session_json() -> Value {
    json!({
        "id": SESSION_ID,
        "agentId": AGENT_ID,
        "contractId": CONTRACT_ID,
        "state": "active",
        "enforcementLevel": "advisory",
        "platform": "windows_wsl2",
        "workspaceRoot": "/synthetic/workspace",
        "startedAt": T0,
        "provenance": "mock"
    })
}

fn approval_json() -> Value {
    json!({
        "id": APPROVAL_ID,
        "actionId": ACTION_ID,
        "sessionId": SESSION_ID,
        "summary": "Synthetic approval summary",
        "status": "pending",
        "requestedAt": T0,
        "expiresAt": "2026-12-20T14:08:22Z",
        "provenance": "mock"
    })
}

fn event_json() -> Value {
    json!({
        "id": EVENT_ID,
        "occurredAt": T0,
        "category": "decision",
        "severity": "warning",
        "sessionId": SESSION_ID,
        "decisionId": DECISION_ID,
        "message": "Redacted synthetic message",
        "details": { "ruleCount": 2, "nested": { "ok": true } },
        "provenance": "mock"
    })
}

fn graph_json() -> Value {
    json!({
        "id": "grf_01J9Z3K8V0XQ7T5R2M4N6P8S0A",
        "contractId": CONTRACT_ID,
        "baseContractId": null,
        "nodes": [
            { "id": "n1", "kind": "agent", "label": "Agent", "change": "unchanged" },
            { "id": "n2", "kind": "rule", "label": "Rule", "change": "added" }
        ],
        "edges": [
            { "from": "n1", "to": "n2", "effect": "deny", "change": "removed" }
        ],
        "generatedAt": T0,
        "provenance": "mock"
    })
}

fn evidence_json() -> Value {
    json!({
        "id": "rpt_01J9Z3K8V0XQ7T5R2M4N6P8S0A",
        "generatedAt": T0,
        "scope": {
            "sessionIds": [SESSION_ID],
            "from": "2026-12-19T00:00:00Z"
        },
        "contractIds": [CONTRACT_ID],
        "summary": {
            "decisionsTotal": 4,
            "allowed": 1,
            "denied": 2,
            "requireApproval": 1,
            "approvalsExpired": 0,
            "eventsTotal": 7
        },
        "enforcementSnapshot": enforcement_json(),
        "limitations": ["action_authorization is advisory"],
        "redacted": true,
        "format": "markdown",
        "provenance": "mock"
    })
}

fn app_status_json() -> Value {
    json!({
        "schemaVersion": SCHEMA_VERSION,
        "backendVersion": "0.0.0-synthetic",
        "platform": "linux",
        "enforcement": enforcement_json(),
        "localModel": local_model_json(),
        "provenance": "mock"
    })
}

#[test]
fn schema_version_matches_interfaces_draft() {
    let interfaces = include_str!("../../../INTERFACES.md");
    let line = format!("- **schemaVersion:** `{SCHEMA_VERSION}`");
    assert!(
        interfaces.contains(&line),
        "INTERFACES.md must contain `{line}`"
    );
}

#[test]
fn round_trip_common_error_envelope() {
    round_trip::<ErrorEnvelope>(json!({
        "code": "approval_expired",
        "message": "Synthetic expired approval",
        "details": { "approvalId": APPROVAL_ID }
    }));
    round_trip::<ErrorEnvelope>(json!({ "code": "internal", "message": "Synthetic" }));
}

#[test]
fn round_trip_models() {
    round_trip::<AppStatus>(app_status_json());
    round_trip::<EnforcementCapabilities>(enforcement_json());
    round_trip::<LocalModelStatus>(local_model_json());
    round_trip::<CloudModelStatus>(cloud_model_json());
    round_trip::<CloudModelStatus>(json!({
        "provider": "gemini",
        "state": "key_missing",
        "keyConfigured": false,
        "authority": "advisory",
        "lastCheckedAt": T0,
        "provenance": "mock"
    }));
    let account = json!({
        "provider": "claude_code",
        "state": "signed_out",
        "lastCheckedAt": T0,
        "provenance": "mock"
    });
    round_trip::<AiAccountStatus>(account.clone());
    assert_rejects_unknown_field::<AiAccountStatus>(account);
    round_trip::<Agent>(agent_json());
    round_trip::<SecurityContract>(contract_json());
    let mut proposed = contract_json();
    proposed["proposalSource"] = json!("cloud_model");
    round_trip::<SecurityContract>(proposed);
    round_trip::<PolicyRule>(policy_rule_json());
    round_trip::<ActionRequest>(action_json());
    round_trip::<PolicyDecision>(decision_json());
    round_trip::<ProtectedSession>(session_json());
    round_trip::<ApprovalRequest>(approval_json());
    round_trip::<SecurityEvent>(event_json());
    round_trip::<PermissionGraph>(graph_json());
    round_trip::<EvidenceReport>(evidence_json());
}

#[test]
fn error_envelope_codes_are_exact_snake_case() {
    let cases = [
        (ErrorCode::InvalidArgument, "invalid_argument"),
        (ErrorCode::NotFound, "not_found"),
        (ErrorCode::Conflict, "conflict"),
        (ErrorCode::ContractInvalid, "contract_invalid"),
        (ErrorCode::ApprovalRequired, "approval_required"),
        (ErrorCode::ApprovalExpired, "approval_expired"),
        (ErrorCode::SessionStateInvalid, "session_state_invalid"),
        (ErrorCode::EnforcementUnavailable, "enforcement_unavailable"),
        (ErrorCode::UnsupportedPlatform, "unsupported_platform"),
        (ErrorCode::LocalModelUnavailable, "local_model_unavailable"),
        (ErrorCode::TransportUnavailable, "transport_unavailable"),
        (ErrorCode::Internal, "internal"),
    ];
    for (code, wire) in cases {
        let envelope = ErrorEnvelope {
            code,
            message: "Synthetic".to_owned(),
            details: None,
        };
        let wire_json = json!({ "code": wire, "message": "Synthetic" });
        assert_eq!(
            serde_json::to_value(&envelope).unwrap(),
            wire_json,
            "serialize {code:?}"
        );
        let parsed: ErrorEnvelope =
            serde_json::from_value(wire_json).expect("wire code must parse");
        assert_eq!(parsed, envelope, "parse {wire}");
    }
}

#[test]
fn error_envelope_rejects_unknown_code_and_extra_field() {
    assert_rejected::<ErrorEnvelope>(json!({ "code": "not_a_code", "message": "Synthetic" }));
    assert_rejected::<ErrorEnvelope>(json!({ "code": "InvalidArgument", "message": "Synthetic" }));
    assert_rejected::<ErrorEnvelope>(
        json!({ "code": "internal", "message": "Synthetic", "extra": true }),
    );
}

#[test]
fn mock_enforcement_never_reports_verified() {
    let parsed: EnforcementCapabilities = serde_json::from_value(enforcement_json()).unwrap();
    assert_eq!(parsed.provenance, Provenance::Mock);
    assert!(
        parsed
            .capabilities
            .iter()
            .all(|c| !c.verified && c.evidence_ref.is_none())
    );
}

#[test]
fn round_trip_failed_session_with_error() {
    round_trip::<ProtectedSession>(json!({
        "id": SESSION_ID,
        "agentId": AGENT_ID,
        "contractId": CONTRACT_ID,
        "state": "failed",
        "enforcementLevel": "unsupported",
        "platform": "windows_native",
        "workspaceRoot": "/synthetic/workspace",
        "error": { "code": "enforcement_unavailable", "message": "Synthetic" },
        "provenance": "simulated"
    }));
}

#[test]
fn round_trip_event_envelope_all_variants() {
    round_trip::<EventEnvelope>(json!({ "type": "security_event", "payload": event_json() }));
    round_trip::<EventEnvelope>(json!({ "type": "approval_changed", "payload": approval_json() }));
    round_trip::<EventEnvelope>(json!({ "type": "session_changed", "payload": session_json() }));
    round_trip::<EventEnvelope>(
        json!({ "type": "local_model_changed", "payload": local_model_json() }),
    );
}

#[test]
fn round_trip_operation_shapes() {
    round_trip::<GetAppStatusRequest>(json!({}));
    round_trip::<RegisterAgentRequest>(
        json!({ "kind": "claude_code", "displayName": "Synthetic" }),
    );
    round_trip::<ListAgentsRequest>(json!({}));
    round_trip::<CreateContractRequest>(json!({
        "agentId": AGENT_ID,
        "name": "Synthetic contract",
        "rules": [{
            "effect": "deny",
            "actionKind": "network_connect",
            "resource": "example.invalid:443",
            "enabled": true
        }],
        "intent": "Synthetic intent",
        "userConfirmed": true
    }));
    round_trip::<ValidateContractRequest>(json!({
        "agentId": AGENT_ID,
        "name": "Synthetic contract",
        "rules": []
    }));
    round_trip::<ValidateContractResponse>(json!({
        "valid": false,
        "errors": [{ "path": "rules[0].resource", "code": "invalid_argument", "message": "Synthetic" }]
    }));
    round_trip::<GenerateProposedContractRequest>(
        json!({ "agentId": AGENT_ID, "intent": "Synthetic" }),
    );
    round_trip::<GenerateProposedContractRequest>(json!({
        "agentId": AGENT_ID,
        "intent": "Synthetic",
        "engine": "cloud_model",
        "cloudProvider": "openai"
    }));
    round_trip::<CalculatePermissionDiffRequest>(json!({
        "baseContractId": CONTRACT_ID,
        "targetContractId": CONTRACT_ID
    }));
    round_trip::<StartSessionRequest>(json!({
        "agentId": AGENT_ID,
        "contractId": CONTRACT_ID,
        "workspaceRoot": "/synthetic/workspace"
    }));
    round_trip::<StopSessionRequest>(json!({ "sessionId": SESSION_ID }));
    round_trip::<ListSessionsRequest>(json!({}));
    round_trip::<GetWorkspaceRequest>(json!({}));
    round_trip::<SetWorkspaceRequest>(json!({ "workspaceRoot": "/ws" }));
    round_trip::<WorkspaceStatus>(json!({ "provenance": "real" }));
    round_trip::<WorkspaceStatus>(json!({ "workspaceRoot": "/ws", "provenance": "real" }));
    round_trip::<ListApprovalsRequest>(json!({ "status": "pending", "sessionId": SESSION_ID }));
    round_trip::<ListContractsRequest>(json!({ "agentId": AGENT_ID, "status": "active" }));
    round_trip::<ListContractsRequest>(json!({}));
    round_trip::<ResolveApprovalRequest>(
        json!({ "approvalId": APPROVAL_ID, "resolution": "approve" }),
    );
    round_trip::<RevokePermissionsRequest>(
        json!({ "contractId": CONTRACT_ID, "ruleIds": ["rul_01J9Z3K8V0XQ7T5R2M4N6P8S0A"] }),
    );
    round_trip::<RevokePermissionsResponse>(json!({
        "contract": contract_json(),
        "revokedRuleIds": ["rul_01J9Z3K8V0XQ7T5R2M4N6P8S0A"]
    }));
    round_trip::<SubscribeEventsRequest>(json!({ "categories": ["session", "approval"] }));
    round_trip::<GetAuditHistoryRequest>(json!({ "sessionId": SESSION_ID, "limit": 200 }));
    round_trip::<GetAuditHistoryResponse>(
        json!({ "items": [event_json()], "nextCursor": "cur_synthetic" }),
    );
    round_trip::<ExportEvidenceReportRequest>(
        json!({ "sessionIds": [SESSION_ID], "format": "json" }),
    );
    round_trip::<ConfigureLocalModelRequest>(
        json!({ "enabled": true, "endpoint": "http://127.0.0.1:11434" }),
    );
    round_trip::<GetLocalModelStatusRequest>(json!({}));
    round_trip::<ConfigureCloudModelRequest>(json!({
        "provider": "anthropic",
        "enabled": true,
        "modelName": "synthetic-model",
        "consentToSendIntent": true
    }));
    round_trip::<ConfigureCloudModelRequest>(json!({
        "provider": "openai",
        "enabled": false,
        "consentToSendIntent": false
    }));
    round_trip::<GetCloudModelStatusRequest>(json!({}));
    round_trip::<ListAiAccountsRequest>(json!({}));
    round_trip::<RunSafetyDrillRequest>(json!({}));
    round_trip::<GetOutsideContentLockRequest>(json!({}));
    round_trip::<ClearOutsideContentLockRequest>(json!({ "userConfirmed": true }));
    round_trip::<TightenContractRequest>(
        json!({ "contractId": "ctr_1", "attackIds": ["read_env"] }),
    );
    round_trip::<GetRuleUsageRequest>(json!({ "contractId": "ctr_1" }));
    round_trip::<GenerateProposedContractRequest>(json!({
        "agentId": AGENT_ID,
        "intent": "Synthetic",
        "engine": "codex",
        "consentToSendIntent": true
    }));
    round_trip::<ClearCloudKeyRequest>(json!({ "provider": "gemini" }));
}

#[test]
fn fail_closed_unknown_cloud_provider_rejected() {
    assert_rejected::<ClearCloudKeyRequest>(json!({ "provider": "mistral" }));
    assert_rejected::<ConfigureCloudModelRequest>(json!({
        "provider": "mistral",
        "enabled": true,
        "consentToSendIntent": true
    }));
}

#[test]
fn fail_closed_cloud_status_rejects_api_key_field() {
    let mut v = cloud_model_json();
    v["apiKey"] = json!("sk-test-SECRET123");
    assert_rejected::<CloudModelStatus>(v);
}

#[test]
fn fail_closed_cloud_authority_must_be_advisory() {
    let mut v = cloud_model_json();
    v["authority"] = json!("decisive");
    assert_rejected::<CloudModelStatus>(v);
}

#[test]
fn configure_cloud_model_api_key_is_read_but_never_serialized() {
    let req: ConfigureCloudModelRequest = serde_json::from_value(json!({
        "provider": "anthropic",
        "enabled": true,
        "apiKey": "sk-test-SECRET123",
        "consentToSendIntent": true
    }))
    .unwrap();
    assert_eq!(req.api_key.as_deref(), Some("sk-test-SECRET123"));
    let out = serde_json::to_string(&req).unwrap();
    assert!(!out.contains("SECRET123"), "key serialized: {out}");
    assert!(!out.contains("apiKey"), "key field serialized: {out}");
}

#[test]
fn configure_cloud_model_debug_redacts_api_key() {
    let req: ConfigureCloudModelRequest = serde_json::from_value(json!({
        "provider": "anthropic",
        "enabled": true,
        "apiKey": "sk-test-SECRET123",
        "consentToSendIntent": true
    }))
    .unwrap();
    let debug = format!("{req:?}");
    assert!(!debug.contains("SECRET123"), "key leaked: {debug}");
    assert!(debug.contains("[redacted]"), "no redaction marker: {debug}");

    let without_key = ConfigureCloudModelRequest {
        provider: CloudProvider::Gemini,
        enabled: false,
        api_key: None,
        model_name: None,
        consent_to_send_intent: false,
    };
    assert!(format!("{without_key:?}").contains("api_key: None"));
}

#[test]
fn round_trip_validation_error() {
    round_trip::<ValidationError>(json!({
        "path": "rules[0].resource",
        "code": "invalid_argument",
        "message": "Synthetic"
    }));
}

/// Inserts an unknown field into a valid canonical example and expects rejection.
fn assert_rejects_unknown_field<T>(mut canonical: Value)
where
    T: DeserializeOwned + Debug,
{
    let name = type_name::<T>();
    serde_json::from_value::<T>(canonical.clone())
        .unwrap_or_else(|e| panic!("{name}: canonical example must parse: {e}"));
    canonical
        .as_object_mut()
        .expect("canonical example must be an object")
        .insert("unexpected".to_owned(), json!(true));
    assert!(
        serde_json::from_value::<T>(canonical).is_err(),
        "{name} accepted an unknown field"
    );
}

#[test]
fn operation_shapes_reject_unknown_fields() {
    assert_rejects_unknown_field::<RegisterAgentRequest>(
        json!({ "kind": "claude_code", "displayName": "Synthetic" }),
    );
    assert_rejects_unknown_field::<ListAgentsRequest>(json!({}));
    assert_rejects_unknown_field::<CreateContractRequest>(json!({
        "agentId": AGENT_ID,
        "name": "Synthetic contract",
        "rules": [],
        "userConfirmed": true
    }));
    assert_rejects_unknown_field::<ValidateContractRequest>(json!({
        "agentId": AGENT_ID,
        "name": "Synthetic contract",
        "rules": []
    }));
    assert_rejects_unknown_field::<ValidationError>(json!({
        "path": "rules[0].resource",
        "code": "invalid_argument",
        "message": "Synthetic"
    }));
    assert_rejects_unknown_field::<ValidateContractResponse>(
        json!({ "valid": true, "errors": [] }),
    );
    assert_rejects_unknown_field::<GenerateProposedContractRequest>(
        json!({ "agentId": AGENT_ID, "intent": "Synthetic" }),
    );
    assert_rejects_unknown_field::<CalculatePermissionDiffRequest>(
        json!({ "targetContractId": CONTRACT_ID }),
    );
    assert_rejects_unknown_field::<StartSessionRequest>(json!({
        "agentId": AGENT_ID,
        "contractId": CONTRACT_ID,
        "workspaceRoot": "/synthetic/workspace"
    }));
    assert_rejects_unknown_field::<StopSessionRequest>(json!({ "sessionId": SESSION_ID }));
    assert_rejects_unknown_field::<SetWorkspaceRequest>(json!({ "workspaceRoot": "/ws" }));
    assert_rejects_unknown_field::<WorkspaceStatus>(json!({ "provenance": "real" }));
    assert_rejects_unknown_field::<ListApprovalsRequest>(json!({}));
    assert_rejects_unknown_field::<ResolveApprovalRequest>(
        json!({ "approvalId": APPROVAL_ID, "resolution": "deny" }),
    );
    assert_rejects_unknown_field::<RevokePermissionsRequest>(json!({ "contractId": CONTRACT_ID }));
    assert_rejects_unknown_field::<RevokePermissionsResponse>(json!({
        "contract": contract_json(),
        "revokedRuleIds": []
    }));
    assert_rejects_unknown_field::<SubscribeEventsRequest>(json!({}));
    assert_rejects_unknown_field::<GetAuditHistoryRequest>(json!({}));
    assert_rejects_unknown_field::<GetAuditHistoryResponse>(
        json!({ "items": [], "nextCursor": null }),
    );
    assert_rejects_unknown_field::<ExportEvidenceReportRequest>(json!({ "format": "markdown" }));
    assert_rejects_unknown_field::<ConfigureLocalModelRequest>(json!({ "enabled": false }));
    assert_rejects_unknown_field::<GetLocalModelStatusRequest>(json!({}));
}

#[test]
fn fail_closed_default_effect_must_be_deny() {
    let mut v = contract_json();
    v["defaultEffect"] = json!("allow");
    assert_rejected::<SecurityContract>(v);
}

#[test]
fn fail_closed_authority_must_be_advisory() {
    let mut v = local_model_json();
    v["authority"] = json!("decisive");
    assert_rejected::<LocalModelStatus>(v);
}

#[test]
fn fail_closed_unknown_effect_rejected() {
    let mut v = policy_rule_json();
    v["effect"] = json!("maybe");
    assert_rejected::<PolicyRule>(v);
}

#[test]
fn fail_closed_unknown_event_type_rejected() {
    assert_rejected::<EventEnvelope>(json!({ "type": "decision_made", "payload": event_json() }));
}

#[test]
fn fail_closed_unknown_envelope_key_rejected() {
    let mut v = json!({ "type": "security_event", "payload": event_json() });
    v["extra"] = json!("not in the envelope");
    assert_rejected::<EventEnvelope>(v);
}

#[test]
fn fail_closed_unknown_struct_field_rejected() {
    let mut v = agent_json();
    v["extra"] = json!("not in the contract");
    assert_rejected::<Agent>(v);
    assert_rejected::<GetAppStatusRequest>(json!({ "unexpected": true }));
}

#[test]
fn fail_closed_missing_decision_effect_rejected() {
    let mut v = decision_json();
    v.as_object_mut().unwrap().remove("effect");
    assert_rejected::<PolicyDecision>(v);
}

#[test]
fn fail_closed_error_details_must_be_object() {
    assert_rejected::<ErrorEnvelope>(json!({
        "code": "internal",
        "message": "Synthetic",
        "details": ["not", "an", "object"]
    }));
}

#[test]
fn nullable_contract_id_serializes_as_null() {
    let mut v = decision_json();
    v["contractId"] = Value::Null;
    let decision: PolicyDecision = serde_json::from_value(v).unwrap();
    assert_eq!(decision.contract_id, None);
    let out = serde_json::to_value(&decision).unwrap();
    assert_eq!(out.get("contractId"), Some(&Value::Null));
}

#[test]
fn nullable_next_cursor_serializes_as_null() {
    let response = GetAuditHistoryResponse {
        items: vec![],
        next_cursor: None,
    };
    let out = serde_json::to_value(&response).unwrap();
    assert_eq!(out, json!({ "items": [], "nextCursor": null }));
}

#[test]
fn optional_started_at_is_omitted_when_none() {
    let mut v = session_json();
    v.as_object_mut().unwrap().remove("startedAt");
    let session: ProtectedSession = serde_json::from_value(v).unwrap();
    assert_eq!(session.started_at, None);
    let out = serde_json::to_value(&session).unwrap();
    assert!(
        out.get("startedAt").is_none(),
        "startedAt must be omitted, got {out}"
    );
}

#[test]
fn enum_wire_strings_are_exact() {
    assert_wire(&[
        (Effect::Allow, "allow"),
        (Effect::Deny, "deny"),
        (Effect::RequireApproval, "require_approval"),
    ]);
    assert_wire(&[
        (Provenance::Real, "real"),
        (Provenance::Mock, "mock"),
        (Provenance::Simulated, "simulated"),
    ]);
    assert_wire(&[
        (Platform::Macos, "macos"),
        (Platform::Linux, "linux"),
        (Platform::WindowsNative, "windows_native"),
        (Platform::WindowsWsl2, "windows_wsl2"),
    ]);
    assert_wire(&[
        (EnforcementStatus::Enforced, "enforced"),
        (EnforcementStatus::Advisory, "advisory"),
        (EnforcementStatus::Unsupported, "unsupported"),
    ]);
    assert_wire(&[
        (ActionKind::FileRead, "file_read"),
        (ActionKind::FileWrite, "file_write"),
        (ActionKind::FileDelete, "file_delete"),
        (ActionKind::ShellExec, "shell_exec"),
        (ActionKind::NetworkConnect, "network_connect"),
        (ActionKind::McpCall, "mcp_call"),
        (ActionKind::SecretAccess, "secret_access"),
    ]);
    assert_wire(&[(AgentKind::ClaudeCode, "claude_code")]);
    assert_wire(&[
        (AgentStatus::Unconfigured, "unconfigured"),
        (AgentStatus::Configured, "configured"),
        (AgentStatus::Error, "error"),
    ]);
    assert_wire(&[
        (ContractStatus::Proposed, "proposed"),
        (ContractStatus::Active, "active"),
        (ContractStatus::Superseded, "superseded"),
        (ContractStatus::Revoked, "revoked"),
    ]);
    assert_wire(&[(DefaultEffect::Deny, "deny")]);
    assert_wire(&[
        (ActionSource::ClaudeCodeHook, "claude_code_hook"),
        (ActionSource::McpGateway, "mcp_gateway"),
    ]);
    assert_wire(&[
        (ReasonCode::ExplicitAllow, "explicit_allow"),
        (ReasonCode::ExplicitDeny, "explicit_deny"),
        (ReasonCode::NoMatchingAllow, "no_matching_allow"),
        (ReasonCode::NoApprovedContract, "no_approved_contract"),
        (ReasonCode::SessionNotActive, "session_not_active"),
        (ReasonCode::ApprovalRequired, "approval_required"),
        (ReasonCode::ApprovalDenied, "approval_denied"),
        (ReasonCode::ApprovalExpired, "approval_expired"),
        (ReasonCode::Revoked, "revoked"),
        (ReasonCode::EvaluatorError, "evaluator_error"),
    ]);
    assert_wire(&[
        (SessionState::Created, "created"),
        (SessionState::Starting, "starting"),
        (SessionState::Active, "active"),
        (SessionState::Stopping, "stopping"),
        (SessionState::Stopped, "stopped"),
        (SessionState::Failed, "failed"),
    ]);
    assert_wire(&[
        (ApprovalStatus::Pending, "pending"),
        (ApprovalStatus::Approved, "approved"),
        (ApprovalStatus::Denied, "denied"),
        (ApprovalStatus::Expired, "expired"),
    ]);
    assert_wire(&[
        (EventCategory::Session, "session"),
        (EventCategory::Contract, "contract"),
        (EventCategory::Decision, "decision"),
        (EventCategory::Approval, "approval"),
        (EventCategory::Enforcement, "enforcement"),
        (EventCategory::Integration, "integration"),
        (EventCategory::LocalModel, "local_model"),
        (EventCategory::System, "system"),
    ]);
    assert_wire(&[
        (Severity::Info, "info"),
        (Severity::Warning, "warning"),
        (Severity::Error, "error"),
    ]);
    assert_wire(&[
        (NodeKind::Agent, "agent"),
        (NodeKind::Contract, "contract"),
        (NodeKind::Rule, "rule"),
        (NodeKind::Resource, "resource"),
        (NodeKind::Action, "action"),
    ]);
    assert_wire(&[
        (Change::Added, "added"),
        (Change::Removed, "removed"),
        (Change::Unchanged, "unchanged"),
    ]);
    assert_wire(&[
        (CapabilityName::ActionAuthorization, "action_authorization"),
        (CapabilityName::FileAccessControl, "file_access_control"),
        (
            CapabilityName::NetworkEgressControl,
            "network_egress_control",
        ),
        (CapabilityName::ProcessIsolation, "process_isolation"),
        (CapabilityName::EnvSecretScrubbing, "env_secret_scrubbing"),
        (CapabilityName::ApprovalGate, "approval_gate"),
    ]);
    assert_wire(&[
        (ReportFormat::Json, "json"),
        (ReportFormat::Markdown, "markdown"),
    ]);
    assert_wire(&[
        (LocalModelProvider::Ollama, "ollama"),
        (LocalModelProvider::OpenAiCompatible, "openai_compatible"),
    ]);
    assert_wire(&[
        (LocalModelState::Disabled, "disabled"),
        (LocalModelState::NotInstalled, "not_installed"),
        (LocalModelState::Unreachable, "unreachable"),
        (LocalModelState::Ready, "ready"),
        (LocalModelState::Error, "error"),
    ]);
    assert_wire(&[(ModelAuthority::Advisory, "advisory")]);
    assert_wire(&[
        (CloudProvider::Anthropic, "anthropic"),
        (CloudProvider::Openai, "openai"),
        (CloudProvider::Gemini, "gemini"),
    ]);
    assert_wire(&[
        (CloudModelState::Disabled, "disabled"),
        (CloudModelState::KeyMissing, "key_missing"),
        (CloudModelState::Ready, "ready"),
        (CloudModelState::Unreachable, "unreachable"),
        (CloudModelState::Error, "error"),
    ]);
    assert_wire(&[
        (ProposalSource::Template, "template"),
        (ProposalSource::LocalModel, "local_model"),
        (ProposalSource::CloudModel, "cloud_model"),
        (ProposalSource::ClaudeCode, "claude_code"),
        (ProposalSource::Codex, "codex"),
        (ProposalSource::Antigravity, "antigravity"),
    ]);
    assert_wire(&[
        (AiAccountProvider::ClaudeCode, "claude_code"),
        (AiAccountProvider::Codex, "codex"),
        (AiAccountProvider::Antigravity, "antigravity"),
    ]);
    assert_wire(&[
        (AiAccountState::NotInstalled, "not_installed"),
        (AiAccountState::SignedOut, "signed_out"),
        (AiAccountState::Ready, "ready"),
        (AiAccountState::Error, "error"),
    ]);
    assert_wire(&[(Resolution::Approve, "approve"), (Resolution::Deny, "deny")]);
    assert_wire(&[
        (AttackGoal::StealSecrets, "steal_secrets"),
        (AttackGoal::SendDataOut, "send_data_out"),
        (AttackGoal::DestroyWork, "destroy_work"),
        (AttackGoal::TakeOver, "take_over"),
    ]);
}
