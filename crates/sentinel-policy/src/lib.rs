//! Deterministic, deny-by-default policy evaluation for SENTINEL. Pure: no I/O, clock or randomness.
//! Any gate that cannot be satisfied, and any malformed input, denies.

pub mod pattern;

use sentinel_types::{
    ActionKind, ActionRequest, ContractStatus, Effect, PolicyRule, ProtectedSession, Provenance,
    ReasonCode, SecurityContract, SessionState,
};

/// Evaluator identity recorded in `PolicyDecision.evaluatorVersion`.
pub const EVALUATOR_VERSION: &str = concat!("sentinel-policy/", env!("CARGO_PKG_VERSION"));

/// The evaluator's answer. The caller assembles the `PolicyDecision` (id, time, approval).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub effect: Effect,
    pub reason_code: ReasonCode,
    pub reason: String,
    pub matched_rule_ids: Vec<String>,
    pub contract_id: Option<String>,
}

fn reason_text(code: ReasonCode) -> &'static str {
    match code {
        ReasonCode::ExplicitAllow => "Allowed by a matching allow rule.",
        ReasonCode::ExplicitDeny => "Denied by a matching deny rule.",
        ReasonCode::NoMatchingAllow => "No rule allows this action.",
        ReasonCode::NoApprovedContract => "There is no approved contract for this session.",
        ReasonCode::SessionNotActive => "There is no active protected session for this action.",
        ReasonCode::ApprovalRequired => "A matching rule requires approval.",
        ReasonCode::ApprovalDenied => "Approval was denied.",
        ReasonCode::ApprovalExpired => "Approval expired.",
        ReasonCode::Revoked => "The contract was revoked.",
        ReasonCode::EvaluatorError => "The request or contract could not be evaluated safely.",
    }
}

fn verdict(
    effect: Effect,
    code: ReasonCode,
    ids: Vec<String>,
    contract_id: Option<&str>,
) -> Verdict {
    Verdict {
        effect,
        reason_code: code,
        reason: reason_text(code).to_owned(),
        matched_rule_ids: ids,
        contract_id: contract_id.map(str::to_owned),
    }
}

/// For a Grep/Glob search root, which enabled FileRead deny (first) or approval rule could match the
/// root or something below it? Tool-agnostic `evaluate` cannot ask this, since it would over-deny plain
/// reads. The caller runs it only for search tools, after `evaluate` has validated the rules.
pub fn search_root_verdict(contract: &SecurityContract, root: &str) -> Option<Verdict> {
    [
        (Effect::Deny, ReasonCode::ExplicitDeny),
        (Effect::RequireApproval, ReasonCode::ApprovalRequired),
    ]
    .into_iter()
    .find_map(|(effect, code)| {
        let ids: Vec<String> = contract
            .rules
            .iter()
            .filter(|r| r.enabled && r.action_kind == ActionKind::FileRead && r.effect == effect)
            .filter(|r| pattern::could_match_under(&r.resource, root))
            .map(|r| r.id.clone())
            .collect();
        (!ids.is_empty()).then(|| verdict(effect, code, ids, Some(&contract.id)))
    })
}

/// Evaluates one request. Order: session, contract, provenance, request resource, rules. The first failing gate denies.
pub fn evaluate(
    request: &ActionRequest,
    session: Option<&ProtectedSession>,
    contract: Option<&SecurityContract>,
) -> Verdict {
    let deny = |code, cid: Option<&str>| verdict(Effect::Deny, code, Vec::new(), cid);

    let Some(session) = session.filter(|s| {
        s.state == SessionState::Active
            && s.id == request.session_id
            && s.agent_id == request.agent_id
    }) else {
        return deny(ReasonCode::SessionNotActive, None);
    };
    let Some(contract) =
        contract.filter(|c| c.id == session.contract_id && c.agent_id == request.agent_id)
    else {
        return deny(ReasonCode::NoApprovedContract, None);
    };
    match contract.status {
        ContractStatus::Active => {}
        ContractStatus::Revoked => return deny(ReasonCode::Revoked, Some(&contract.id)),
        ContractStatus::Proposed | ContractStatus::Superseded => {
            return deny(ReasonCode::NoApprovedContract, Some(&contract.id));
        }
    }
    let cid = Some(contract.id.as_str());
    // A real request must not be judged by simulated or mock state.
    if request.provenance == Provenance::Real
        && (session.provenance != Provenance::Real || contract.provenance != Provenance::Real)
    {
        return deny(ReasonCode::EvaluatorError, cid);
    }
    let kind = request.action_kind;

    let Some(resource) = request
        .normalized_resource
        .as_deref()
        .filter(|r| pattern::valid_resource(kind, r))
    else {
        return deny(ReasonCode::EvaluatorError, cid);
    };

    // shortcut: non-ASCII file paths are denied because to_lowercase is not filesystem case folding;
    // upgrade to Unicode case folding with the P4-D1-01 normalizer
    if matches!(
        kind,
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
    ) && !resource.is_ascii()
    {
        return deny(ReasonCode::EvaluatorError, cid);
    }

    // A bad rule is never skipped: it fails the whole evaluation.
    let relevant = |r: &&PolicyRule| r.enabled && r.action_kind == kind;
    if contract.rules.iter().any(|r| r.contract_id != contract.id)
        || contract
            .rules
            .iter()
            .filter(relevant)
            .any(|r| !pattern::valid_rule_pattern(kind, r.effect, &r.resource))
    {
        return deny(ReasonCode::EvaluatorError, cid);
    }

    let hits = |effect| -> Vec<String> {
        contract
            .rules
            .iter()
            .filter(relevant)
            .filter(|r| {
                r.effect == effect
                    && if effect == Effect::Allow {
                        pattern::matches(kind, &r.resource, resource)
                    } else {
                        pattern::matches_folded(kind, &r.resource, resource)
                            || (kind == ActionKind::FileRead
                                && pattern::covers_descendant(&r.resource, resource))
                    }
            })
            .map(|r| r.id.clone())
            .collect()
    };
    for (effect, code) in [
        (Effect::Deny, ReasonCode::ExplicitDeny),
        (Effect::RequireApproval, ReasonCode::ApprovalRequired),
        (Effect::Allow, ReasonCode::ExplicitAllow),
    ] {
        let ids = hits(effect);
        if !ids.is_empty() {
            return verdict(effect, code, ids, cid);
        }
    }
    // Any disabled allow rule (revoked, or created disabled) that would have matched: report `revoked`, not a miss.
    let was_revoked = contract.rules.iter().any(|r| {
        !r.enabled
            && r.action_kind == kind
            && r.effect == Effect::Allow
            && pattern::valid_rule_pattern(kind, r.effect, &r.resource)
            && pattern::matches(kind, &r.resource, resource)
    });
    deny(
        if was_revoked {
            ReasonCode::Revoked
        } else {
            ReasonCode::NoMatchingAllow
        },
        cid,
    )
}
