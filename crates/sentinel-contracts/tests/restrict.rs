//! `restrict_contract` only narrows: synthetic values only.

use sentinel_contracts::restrict_contract;
use sentinel_types::{
    ActionKind, ContractStatus, DefaultEffect, Effect, ErrorCode, PolicyRule, PolicyRuleInput,
    Provenance, SecurityContract,
};

const NOW: &str = "2026-12-20T14:03:22Z";
const LATER: &str = "2026-12-20T15:00:00Z";

fn input(effect: Effect, resource: &str) -> PolicyRuleInput {
    PolicyRuleInput {
        effect,
        action_kind: ActionKind::FileRead,
        resource: resource.to_owned(),
        description: None,
        enabled: true,
    }
}

fn contract(status: ContractStatus) -> SecurityContract {
    let rule = |id: &str, effect, resource: &str, enabled| PolicyRule {
        id: id.to_owned(),
        contract_id: "ctr_1".to_owned(),
        effect,
        action_kind: ActionKind::FileRead,
        resource: resource.to_owned(),
        description: None,
        enabled,
    };
    SecurityContract {
        id: "ctr_1".to_owned(),
        agent_id: "agt_1".to_owned(),
        name: "Synthetic contract".to_owned(),
        status,
        default_effect: DefaultEffect::Deny,
        intent: None,
        proposal_source: None,
        rules: vec![
            rule("rul_a", Effect::Allow, "/ws/**", true),
            rule("rul_b", Effect::Deny, "/ws/**/.env", true),
            rule("rul_c", Effect::Deny, "/ws/off", false),
        ],
        approved_at: None,
        provenance: Provenance::Mock,
        created_at: NOW.to_owned(),
        updated_at: NOW.to_owned(),
    }
}

fn restrict(
    c: &SecurityContract,
    rules: Vec<PolicyRuleInput>,
) -> Result<sentinel_types::TightenContractResponse, ErrorCode> {
    let mut n = 0;
    let mut ids = |prefix: &str| {
        n += 1;
        format!("{prefix}new{n}")
    };
    restrict_contract(c, rules, &mut ids, LATER).map_err(|e| e.code)
}

#[test]
fn adds_deny_and_approval_rules_and_keeps_the_rest() {
    let before = contract(ContractStatus::Active);
    let done = restrict(
        &before,
        vec![
            input(Effect::Deny, "/ws/**/*.pem"),
            input(Effect::RequireApproval, "/ws/ci/**"),
        ],
    )
    .unwrap();
    assert_eq!(done.added_rule_ids, ["rul_new1", "rul_new2"]);
    assert_eq!(done.contract.id, before.id);
    assert_eq!(done.contract.rules[..3], before.rules[..]);
    assert!(done.contract.rules.iter().all(|r| r.contract_id == "ctr_1"));
    assert_eq!(done.contract.updated_at, LATER);
}

#[test]
fn skips_a_rule_that_is_already_on_but_not_a_disabled_one() {
    let before = contract(ContractStatus::Active);
    let done = restrict(&before, vec![input(Effect::Deny, "/ws/**/.env")]).unwrap();
    assert_eq!((done.contract, done.added_rule_ids.len()), (before, 0));
    let twice = vec![
        input(Effect::Deny, "/ws/off"),
        input(Effect::Deny, "/ws/off"),
    ];
    let done = restrict(&contract(ContractStatus::Active), twice).unwrap();
    assert_eq!(done.added_rule_ids, ["rul_new1"]);
}

#[test]
fn refuses_anything_that_is_not_a_valid_restriction() {
    let active = contract(ContractStatus::Active);
    let good = input(Effect::Deny, "/ws/x");
    for bad in [
        input(Effect::Allow, "/ws/x"),
        input(Effect::Deny, "relative"),
        PolicyRuleInput {
            enabled: false,
            ..good.clone()
        },
    ] {
        assert_eq!(
            restrict(&active, vec![good.clone(), bad]).unwrap_err(),
            ErrorCode::InvalidArgument
        );
    }
    let many = (0..1000).map(|n| input(Effect::Deny, &format!("/ws/{n}")));
    assert_eq!(
        restrict(&active, many.collect()).unwrap_err(),
        ErrorCode::InvalidArgument
    );
    for status in [
        ContractStatus::Revoked,
        ContractStatus::Superseded,
        ContractStatus::Proposed,
    ] {
        assert_eq!(
            restrict(&contract(status), vec![good.clone()]).unwrap_err(),
            ErrorCode::Conflict
        );
    }
}
