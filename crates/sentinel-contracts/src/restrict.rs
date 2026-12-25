//! Adds deny rules, or approval rules for what is allowed now, to an active contract. Pure: the input is
//! never mutated. The counterpart of `revoke_permissions`: both only narrow, so neither needs a new contract or
//! session.

use sentinel_types::{
    ActionKind, ContractStatus, Effect, ErrorCode, ErrorEnvelope, PolicyRule, PolicyRuleInput,
    SecurityContract, TightenContractResponse,
};

use crate::{MAX_RULES, validate_rule_resource};

/// Rules the contract already has (same kind, effect and resource, enabled) are skipped. An `allow` rule, a
/// disabled one, an invalid resource, or an approval rule that could widen refuses the whole call, and then
/// nothing changes.
pub fn restrict_contract(
    contract: &SecurityContract,
    rules: Vec<PolicyRuleInput>,
    ids: &mut dyn FnMut(&str) -> String,
    now: &str,
) -> Result<TightenContractResponse, ErrorEnvelope> {
    if contract.status != ContractStatus::Active {
        return Err(error(ErrorCode::Conflict, "contract is not active"));
    }
    let mut narrowed = contract.clone();
    let mut added_rule_ids = Vec::new();
    for input in rules {
        if input.effect == Effect::Allow || !input.enabled {
            return Err(error(
                ErrorCode::InvalidArgument,
                "only enabled deny or approval rules can be added",
            ));
        }
        validate_rule_resource(input.action_kind, input.effect, &input.resource)
            .map_err(|_| error(ErrorCode::InvalidArgument, "rule resource is not valid"))?;
        if narrowed.rules.iter().any(|r| {
            r.enabled
                && (r.action_kind, r.effect, &r.resource)
                    == (input.action_kind, input.effect, &input.resource)
        }) {
            continue;
        }
        // An approval rule also makes a denied action approvable, so it must name exactly what an allow rule
        // names. Not for files: approval rules ignore case there and allow rules do not.
        let is_file = matches!(
            input.action_kind,
            ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
        );
        if input.effect == Effect::RequireApproval
            && (is_file
                || !contract.rules.iter().any(|r| {
                    r.enabled
                        && (r.action_kind, r.effect, &r.resource)
                            == (input.action_kind, Effect::Allow, &input.resource)
                }))
        {
            return Err(error(
                ErrorCode::InvalidArgument,
                "approval rule would widen the contract",
            ));
        }
        let id = ids("rul_");
        added_rule_ids.push(id.clone());
        narrowed.rules.push(PolicyRule {
            id,
            contract_id: contract.id.clone(),
            effect: input.effect,
            action_kind: input.action_kind,
            resource: input.resource,
            description: input.description,
            enabled: true,
        });
    }
    if narrowed.rules.len() > MAX_RULES {
        return Err(error(
            ErrorCode::InvalidArgument,
            "contract has too many rules",
        ));
    }
    if !added_rule_ids.is_empty() {
        narrowed.updated_at = now.to_owned();
    }
    Ok(TightenContractResponse {
        contract: narrowed,
        added_rule_ids,
    })
}

fn error(code: ErrorCode, message: &str) -> ErrorEnvelope {
    ErrorEnvelope {
        code,
        message: message.to_owned(),
        details: None,
    }
}
