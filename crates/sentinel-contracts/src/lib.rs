//! Contract validation for the SENTINEL backend (P2-D1-02).
//!
//! Pure functions over the wire types in `sentinel-types`. Error messages are fixed
//! descriptions: raw names, resources and intent text are never echoed.

mod diff;
mod restrict;
mod revoke;

pub use diff::calculate_permission_diff;
pub use restrict::restrict_contract;
pub use revoke::revoke_permissions;

use sentinel_policy::pattern::{self, PatternError, is_format_char};
use sentinel_types::{
    ActionKind, CreateContractRequest, Effect, ErrorCode, ErrorEnvelope, PolicyRuleInput,
    ValidateContractRequest, ValidateContractResponse, ValidationError,
};

mod templates;

pub use templates::{TEMPLATES, Template, propose_from_template};

const MAX_NAME_CHARS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 500;
pub const MAX_INTENT_CHARS: usize = 4000;
const MAX_RULES: usize = 1000;

/// Collects every contract error. `valid` is true exactly when `errors` is empty.
pub fn validate_contract(req: &ValidateContractRequest) -> ValidateContractResponse {
    let errors = contract_errors(&req.agent_id, &req.name, &req.rules);
    ValidateContractResponse {
        valid: errors.is_empty(),
        errors,
    }
}

/// Gate for `create_contract`. Approval is checked before validity.
pub fn check_create_contract(req: &CreateContractRequest) -> Result<(), ErrorEnvelope> {
    if !req.user_confirmed {
        return Err(ErrorEnvelope {
            code: ErrorCode::ApprovalRequired,
            message: "user confirmation is required to create a contract".to_owned(),
            details: None,
        });
    }
    let mut errors = contract_errors(&req.agent_id, &req.name, &req.rules);
    // Intent is free text and never logged, so it is checked for length only.
    if req
        .intent
        .as_deref()
        .is_some_and(|intent| intent.chars().count() > MAX_INTENT_CHARS)
    {
        record(
            &mut errors,
            "intent",
            Err("must be at most 4000 characters"),
        );
    }
    if errors.is_empty() {
        return Ok(());
    }
    Err(contract_invalid(errors))
}

/// The `contract_invalid` error for a non-empty error list, shared by the create gate and the permission diff.
fn contract_invalid(errors: Vec<ValidationError>) -> ErrorEnvelope {
    // Serializing plain strings and enums cannot fail; if it ever did, the error still fails closed without details.
    let details = serde_json::to_value(&errors)
        .ok()
        .map(|list| serde_json::Map::from_iter([("errors".to_owned(), list)]));
    ErrorEnvelope {
        code: ErrorCode::ContractInvalid,
        message: "contract failed validation".to_owned(),
        details,
    }
}

fn contract_errors(agent_id: &str, name: &str, rules: &[PolicyRuleInput]) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    record(&mut errors, "agentId", check_agent_id(agent_id));
    record(&mut errors, "name", check_name(name));
    if rules.len() > MAX_RULES {
        record(&mut errors, "rules", Err("must contain at most 1000 rules"));
        return errors;
    }
    for (i, rule) in rules.iter().enumerate() {
        record(
            &mut errors,
            format!("rules[{i}].resource"),
            validate_rule_resource(rule.action_kind, rule.effect, &rule.resource),
        );
        if let Some(description) = &rule.description {
            record(
                &mut errors,
                format!("rules[{i}].description"),
                check_description(description),
            );
        }
    }
    errors
}

fn record(
    errors: &mut Vec<ValidationError>,
    path: impl Into<String>,
    check: Result<(), &'static str>,
) {
    if let Err(message) = check {
        errors.push(ValidationError {
            path: path.into(),
            code: ErrorCode::ContractInvalid,
            message: message.to_owned(),
        });
    }
}

fn check_agent_id(agent_id: &str) -> Result<(), &'static str> {
    let valid = agent_id
        .strip_prefix("agt_")
        .is_some_and(|body| body.len() == 26 && body.bytes().all(is_crockford_upper));
    if valid {
        Ok(())
    } else {
        Err("must be 'agt_' followed by 26 uppercase Crockford base32 characters")
    }
}

fn is_crockford_upper(b: u8) -> bool {
    matches!(
        b,
        b'0'..=b'9' | b'A'..=b'H' | b'J' | b'K' | b'M' | b'N' | b'P'..=b'T' | b'V'..=b'Z'
    )
}

fn check_name(name: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        Err("must not be empty")
    } else if name.chars().count() > MAX_NAME_CHARS {
        Err("must be at most 200 characters")
    } else if name.chars().any(char::is_control) {
        Err("must not contain control characters")
    } else if name.chars().any(is_format_char) {
        Err("must not contain invisible or bidirectional format characters")
    } else {
        Ok(())
    }
}

fn check_description(description: &str) -> Result<(), &'static str> {
    if description.chars().count() > MAX_DESCRIPTION_CHARS {
        Err("must be at most 500 characters")
    } else if description.chars().any(char::is_control) {
        Err("must not contain control characters")
    } else if description.chars().any(is_format_char) {
        Err("must not contain invisible or bidirectional format characters")
    } else {
        Ok(())
    }
}

/// Checks a resource pattern for one action kind, with allow-rule syntax. The message never contains the pattern itself.
pub fn validate_resource(kind: ActionKind, resource: &str) -> Result<(), &'static str> {
    validate_rule_resource(kind, Effect::Allow, resource)
}

/// Like `validate_resource`, for a rule with `effect`. Only deny and require_approval file rules may
/// use glob forms (`**` segments and `*` inside a segment). The grammar is `sentinel_policy::pattern`.
pub fn validate_rule_resource(
    kind: ActionKind,
    effect: Effect,
    resource: &str,
) -> Result<(), &'static str> {
    pattern::check_rule_pattern(kind, effect, resource).map_err(message)
}

fn message(e: PatternError) -> &'static str {
    match e {
        PatternError::Empty => "must not be empty",
        PatternError::TooLong => "must be at most 4096 bytes",
        PatternError::Control => "must not contain control characters",
        PatternError::FormatChar => "must not contain invisible or bidirectional format characters",
        PatternError::Whitespace => "must not have leading or trailing whitespace",
        PatternError::NotAbsolute => "must be an absolute path starting with '/'",
        PatternError::PathRoot => "must name a path below '/'",
        PatternError::EmptySegment => "must not contain empty segments ('//' or a trailing '/')",
        PatternError::DotSegment => "must not contain '.' or '..' segments",
        PatternError::SegmentChars => {
            "segments must not contain '*', '?', '[', ']', '{', '}' or '\\' (only a final '**' is allowed)"
        }
        PatternError::GlobChars => "segments must not contain '?', '[', ']', '{', '}' or '\\'",
        PatternError::TooManyStars => "a segment must contain at most 4 '*'",
        PatternError::TooManyGlobstars => "must contain at most 4 '**' segments",
        PatternError::Ipv6 => "IPv6 literals are not supported",
        PatternError::HostTooLong => "host must be at most 253 bytes",
        PatternError::WildcardLabels => "wildcard must be '*.' followed by at least two labels",
        PatternError::WildcardNumeric => {
            "wildcard must not be over an IP address (the last label must not be all digits)"
        }
        PatternError::HostLabels => {
            "host labels must be 1-63 characters of a-z, 0-9 or '-', without leading or trailing '-'"
        }
        PatternError::Port => "port must be a decimal number from 1 to 65535 without leading zeros",
        PatternError::PortRequired => "a port is required",
        PatternError::Program => {
            "program name must be 1-255 characters of A-Z, a-z, 0-9, '.', '_', '+', '-' (not '.' or '..')"
        }
        PatternError::Mcp => {
            "must be 'server/tool' with exactly one '/': server is 1-128 of A-Z, a-z, 0-9, '_', '-'; tool is '*' or 1-128 of A-Z, a-z, 0-9, '_', '.', '-' (not '.' or '..')"
        }
        PatternError::Secret => {
            "secret name must be 1-255 characters of A-Z, a-z, 0-9, '_', '.', '-' (not '.' or '..')"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sentinel_policy::pattern::{
        MAX_HOST_BYTES, MAX_LABEL_BYTES, MAX_MCP_PART_BYTES, MAX_NAME_BYTES, MAX_RESOURCE_BYTES,
    };
    use sentinel_types::Effect;

    #[test]
    fn limit_messages_state_their_constants() {
        let cases = [
            (check_name(&"a".repeat(MAX_NAME_CHARS + 1)), MAX_NAME_CHARS),
            (
                check_description(&"a".repeat(MAX_DESCRIPTION_CHARS + 1)),
                MAX_DESCRIPTION_CHARS,
            ),
            (
                validate_resource(ActionKind::NetworkConnect, &"a".repeat(MAX_HOST_BYTES + 1)),
                MAX_HOST_BYTES,
            ),
            (
                validate_resource(
                    ActionKind::NetworkConnect,
                    &format!("{}.com", "a".repeat(MAX_LABEL_BYTES + 1)),
                ),
                MAX_LABEL_BYTES,
            ),
            (
                validate_resource(
                    ActionKind::FileRead,
                    &format!("/{}", "a".repeat(MAX_RESOURCE_BYTES)),
                ),
                MAX_RESOURCE_BYTES,
            ),
            (
                validate_resource(ActionKind::ShellExec, &"a".repeat(MAX_NAME_BYTES + 1)),
                MAX_NAME_BYTES,
            ),
            (
                validate_resource(ActionKind::SecretAccess, &"a".repeat(MAX_NAME_BYTES + 1)),
                MAX_NAME_BYTES,
            ),
            (
                validate_resource(
                    ActionKind::McpCall,
                    &format!("{}/t", "a".repeat(MAX_MCP_PART_BYTES + 1)),
                ),
                MAX_MCP_PART_BYTES,
            ),
        ];
        for (result, limit) in cases {
            let msg = result.expect_err("over-limit input must be rejected");
            assert!(
                msg.contains(&limit.to_string()),
                "{msg:?} does not state {limit}"
            );
        }

        let rule = PolicyRuleInput {
            effect: Effect::Allow,
            action_kind: ActionKind::FileRead,
            resource: "/ws/a".to_owned(),
            description: None,
            enabled: true,
        };
        let rules = vec![rule; MAX_RULES + 1];
        let errors = contract_errors("", "", &rules);
        let rules_error = errors
            .iter()
            .find(|e| e.path == "rules")
            .expect("rule count must be rejected");
        assert!(rules_error.message.contains(&MAX_RULES.to_string()));

        let req = CreateContractRequest {
            agent_id: "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A".to_owned(),
            name: "Synthetic contract".to_owned(),
            rules: Vec::new(),
            intent: Some("a".repeat(MAX_INTENT_CHARS + 1)),
            user_confirmed: true,
        };
        let err = check_create_contract(&req).expect_err("over-limit intent must be rejected");
        let json = serde_json::to_string(&err).expect("error must serialize");
        assert!(json.contains(&format!("must be at most {MAX_INTENT_CHARS} characters")));
    }
}
