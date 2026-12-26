//! Revoke tests for sentinel-contracts (P2-D1-02): synthetic values only.

use sentinel_contracts::revoke_permissions;
use sentinel_types::{
    ActionKind, ContractStatus, DefaultEffect, Effect, ErrorCode, PolicyRule, Provenance,
    SecurityContract,
};

const AGENT_ID: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const CONTRACT_ID: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const NOW: &str = "2026-12-20T14:03:22Z";
const LATER: &str = "2026-12-20T15:00:00Z";
const ALLOW_A: &str = "rul_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const ALLOW_B: &str = "rul_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const DENY_C: &str = "rul_01J9Z3K8V0XQ7T5R2M4N6P8S0C";
const APPROVAL_D: &str = "rul_01J9Z3K8V0XQ7T5R2M4N6P8S0D";
const MISSING: &str = "rul_01J9Z3K8V0XQ7T5R2M4N6P8S0Z";

fn rule(id: &str, effect: Effect) -> PolicyRule {
    PolicyRule {
        id: id.to_owned(),
        contract_id: CONTRACT_ID.to_owned(),
        effect,
        action_kind: ActionKind::FileRead,
        resource: "/ws/synthetic/file.txt".to_owned(),
        description: None,
        enabled: true,
    }
}

/// Two allow rules, one deny and one require_approval, all enabled.
fn contract(status: ContractStatus) -> SecurityContract {
    SecurityContract {
        id: CONTRACT_ID.to_owned(),
        agent_id: AGENT_ID.to_owned(),
        name: "Synthetic contract".to_owned(),
        status,
        default_effect: DefaultEffect::Deny,
        intent: None,
        proposal_source: None,
        rules: vec![
            rule(ALLOW_A, Effect::Allow),
            rule(ALLOW_B, Effect::Allow),
            rule(DENY_C, Effect::Deny),
            rule(APPROVAL_D, Effect::RequireApproval),
        ],
        approved_at: None,
        provenance: Provenance::Mock,
        created_at: NOW.to_owned(),
        updated_at: NOW.to_owned(),
    }
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

fn enabled_of(contract: &SecurityContract, id: &str) -> bool {
    contract
        .rules
        .iter()
        .find(|rule| rule.id == id)
        .expect("fixture rule")
        .enabled
}

#[test]
fn whole_revoke_disables_every_rule_and_sets_status_revoked() {
    let input = contract(ContractStatus::Active);
    let response = revoke_permissions(&input, None, LATER).expect("whole revoke must succeed");
    assert_eq!(response.contract.status, ContractStatus::Revoked);
    assert!(response.contract.rules.iter().all(|rule| !rule.enabled));
    assert_eq!(
        response.revoked_rule_ids,
        ids(&[ALLOW_A, ALLOW_B, DENY_C, APPROVAL_D])
    );
    assert_eq!(response.contract.updated_at, LATER);
    assert_eq!(
        input,
        contract(ContractStatus::Active),
        "input must not change"
    );
}

#[test]
fn named_revoke_disables_one_allow_rule_and_keeps_status() {
    let input = contract(ContractStatus::Active);
    let response = revoke_permissions(&input, Some(&ids(&[ALLOW_A])), LATER)
        .expect("allow revoke must succeed");
    assert_eq!(response.revoked_rule_ids, ids(&[ALLOW_A]));
    assert_eq!(response.contract.status, ContractStatus::Active);
    assert!(!enabled_of(&response.contract, ALLOW_A));
    assert!(enabled_of(&response.contract, ALLOW_B));
    assert!(enabled_of(&response.contract, DENY_C));
    assert!(enabled_of(&response.contract, APPROVAL_D));
    assert_eq!(response.contract.updated_at, LATER);
    assert_eq!(
        input,
        contract(ContractStatus::Active),
        "input must not change"
    );
}

/// A hand-edited contract file can repeat an id. Revoking the allow must not switch off the deny.
#[test]
fn an_id_shared_with_a_deny_rule_is_rejected() {
    let mut contract = contract(ContractStatus::Active);
    contract.rules[2].id = ALLOW_A.to_owned();
    let err = revoke_permissions(&contract, Some(&ids(&[ALLOW_A])), LATER).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidArgument);
}

#[test]
fn deny_rule_is_rejected() {
    let input = contract(ContractStatus::Active);
    let err = revoke_permissions(&input, Some(&ids(&[DENY_C])), LATER)
        .expect_err("deny revoke must fail");
    assert_eq!(err.code, ErrorCode::InvalidArgument);
    assert!(
        err.message.contains("rule") && err.message.contains("is deny"),
        "{}",
        err.message
    );
}

#[test]
fn require_approval_rule_is_rejected() {
    let input = contract(ContractStatus::Active);
    let err = revoke_permissions(&input, Some(&ids(&[APPROVAL_D])), LATER)
        .expect_err("approval revoke must fail");
    assert_eq!(err.code, ErrorCode::InvalidArgument);
    assert!(
        err.message.contains("is require_approval"),
        "{}",
        err.message
    );
}

#[test]
fn mixed_list_with_a_deny_rule_is_rejected_without_partial_revoke() {
    let input = contract(ContractStatus::Active);
    let err = revoke_permissions(&input, Some(&ids(&[ALLOW_A, DENY_C])), LATER)
        .expect_err("mixed revoke must fail");
    assert_eq!(err.code, ErrorCode::InvalidArgument);
    assert_eq!(
        input,
        contract(ContractStatus::Active),
        "input must not change"
    );
    assert!(
        enabled_of(&input, ALLOW_A),
        "allow rule must stay enabled after a rejected call"
    );
}

#[test]
fn unknown_rule_id_is_not_found() {
    let input = contract(ContractStatus::Active);
    let err = revoke_permissions(&input, Some(&ids(&[ALLOW_A, MISSING])), LATER)
        .expect_err("unknown id must fail");
    assert_eq!(err.code, ErrorCode::NotFound);
    assert_eq!(
        input,
        contract(ContractStatus::Active),
        "input must not change"
    );
}

#[test]
fn already_revoked_contract_is_conflict_for_both_forms() {
    let input = contract(ContractStatus::Revoked);
    let whole = revoke_permissions(&input, None, LATER).expect_err("whole revoke must fail");
    assert_eq!(whole.code, ErrorCode::Conflict);
    assert_eq!(whole.message, "contract is already revoked");
    let named = revoke_permissions(&input, Some(&ids(&[ALLOW_A])), LATER)
        .expect_err("named revoke must fail");
    assert_eq!(named.code, ErrorCode::Conflict);
}

#[test]
fn empty_rule_list_is_invalid_argument() {
    let input = contract(ContractStatus::Active);
    let err = revoke_permissions(&input, Some(&[]), LATER).expect_err("empty list must fail");
    assert_eq!(err.code, ErrorCode::InvalidArgument);
    assert_eq!(
        input,
        contract(ContractStatus::Active),
        "input must not change"
    );
}

#[test]
fn duplicate_ids_are_deduplicated_in_first_seen_order() {
    let input = contract(ContractStatus::Active);
    let response = revoke_permissions(&input, Some(&ids(&[ALLOW_B, ALLOW_A, ALLOW_B])), LATER)
        .expect("duplicates must be accepted");
    assert_eq!(response.revoked_rule_ids, ids(&[ALLOW_B, ALLOW_A]));
    assert!(!enabled_of(&response.contract, ALLOW_A));
    assert!(!enabled_of(&response.contract, ALLOW_B));
    assert!(enabled_of(&response.contract, DENY_C));
}
