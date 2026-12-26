//! Permission revoke for a contract (P5-D1-02, contract part; audit event and session stop are the caller's). Pure: the input is never mutated.

use sentinel_types::{
    ContractStatus, Effect, ErrorCode, ErrorEnvelope, RevokePermissionsResponse, SecurityContract,
};

/// Whole-contract revoke (`rule_ids` is None) disables every rule and sets status `revoked`. The caller stops the
/// contract's live sessions. Named revoke disables only the listed rules, and each must be an `allow` rule:
/// removing a deny or require_approval rule would widen access. All ids are checked before anything changes.
pub fn revoke_permissions(
    contract: &SecurityContract,
    rule_ids: Option<&[String]>,
    now: &str,
) -> Result<RevokePermissionsResponse, ErrorEnvelope> {
    if contract.status == ContractStatus::Revoked {
        return Err(error(ErrorCode::Conflict, "contract is already revoked"));
    }
    let mut revoked = contract.clone();
    let revoked_rule_ids = match rule_ids {
        None => {
            revoked.status = ContractStatus::Revoked;
            for rule in &mut revoked.rules {
                rule.enabled = false;
            }
            revoked.rules.iter().map(|rule| rule.id.clone()).collect()
        }
        Some(ids) => {
            let targets = allow_rule_ids(contract, ids)?;
            for rule in &mut revoked.rules {
                if targets.contains(&rule.id) {
                    rule.enabled = false;
                }
            }
            targets
        }
    };
    revoked.updated_at = now.to_owned();
    Ok(RevokePermissionsResponse {
        contract: revoked,
        revoked_rule_ids,
    })
}

/// Validates named ids and returns them deduplicated, in first-seen order.
fn allow_rule_ids(
    contract: &SecurityContract,
    ids: &[String],
) -> Result<Vec<String>, ErrorEnvelope> {
    if ids.is_empty() {
        return Err(error(
            ErrorCode::InvalidArgument,
            "ruleIds must name at least one rule",
        ));
    }
    let mut unique: Vec<String> = Vec::new();
    for id in ids {
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    // Every id is resolved before any effect is checked, so an unknown id is reported as not_found first.
    if !unique
        .iter()
        .all(|id| contract.rules.iter().any(|rule| &rule.id == id))
    {
        return Err(error(ErrorCode::NotFound, "rule not found"));
    }
    // Every rule with the id, not only the first: a contract file edited by hand can repeat one.
    if let Some(rule) = contract
        .rules
        .iter()
        .find(|rule| unique.contains(&rule.id) && rule.effect != Effect::Allow)
    {
        let message = format!(
            "only allow rules can be revoked; rule {} is {}",
            rule.id,
            effect_name(rule.effect)
        );
        return Err(error(ErrorCode::InvalidArgument, message));
    }
    Ok(unique)
}

fn effect_name(effect: Effect) -> &'static str {
    match effect {
        Effect::Allow => "allow",
        Effect::Deny => "deny",
        Effect::RequireApproval => "require_approval",
    }
}

fn error(code: ErrorCode, message: impl Into<String>) -> ErrorEnvelope {
    ErrorEnvelope {
        code,
        message: message.into(),
        details: None,
    }
}
