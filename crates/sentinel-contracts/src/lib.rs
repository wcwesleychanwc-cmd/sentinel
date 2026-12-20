//! Contract validation for the SENTINEL backend (P2-D1-02).
//!
//! Pure functions over the wire types in `sentinel-types`. Error messages are fixed
//! descriptions: raw names, resources and intent text are never echoed.

use sentinel_types::{
    ActionKind, CreateContractRequest, Effect, ErrorCode, ErrorEnvelope, PolicyRuleInput,
    ValidateContractRequest, ValidateContractResponse, ValidationError,
};

const MAX_NAME_CHARS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 500;
const MAX_INTENT_CHARS: usize = 4000;
const MAX_RULES: usize = 1000;
const MAX_RESOURCE_BYTES: usize = 4096;
const MAX_HOST_BYTES: usize = 253;
const MAX_LABEL_BYTES: usize = 63;
const MAX_PROGRAM_BYTES: usize = 255;
const MAX_SECRET_BYTES: usize = 255;
const MAX_MCP_PART_BYTES: usize = 128;
const MAX_GLOBSTARS: usize = 4;
const MAX_STARS_PER_SEGMENT: usize = 4;
const FORBIDDEN_SEGMENT_CHARS: [char; 7] = ['*', '?', '[', ']', '{', '}', '\\'];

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
    // Serializing plain strings and enums cannot fail; if it ever did, the error still fails closed without details.
    let details = serde_json::to_value(&errors)
        .ok()
        .map(|list| serde_json::Map::from_iter([("errors".to_owned(), list)]));
    Err(ErrorEnvelope {
        code: ErrorCode::ContractInvalid,
        message: "contract failed validation".to_owned(),
        details,
    })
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
/// use glob forms (`**` segments and `*` inside a segment). Must stay identical to `sentinel-policy`.
pub fn validate_rule_resource(
    kind: ActionKind,
    effect: Effect,
    resource: &str,
) -> Result<(), &'static str> {
    if resource.is_empty() {
        return Err("must not be empty");
    }
    if resource.len() > MAX_RESOURCE_BYTES {
        return Err("must be at most 4096 bytes");
    }
    if resource.chars().any(char::is_control) {
        return Err("must not contain control characters");
    }
    if resource.chars().any(is_format_char) {
        return Err("must not contain invisible or bidirectional format characters");
    }
    if resource.starts_with(char::is_whitespace) || resource.ends_with(char::is_whitespace) {
        return Err("must not have leading or trailing whitespace");
    }
    match kind {
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete => {
            check_file_path(resource, effect != Effect::Allow)
        }
        ActionKind::NetworkConnect => check_network_target(resource),
        ActionKind::ShellExec => check_program(resource),
        ActionKind::McpCall => check_mcp_target(resource),
        ActionKind::SecretAccess => check_secret_name(resource),
    }
}

// shortcut: Windows-native paths unsupported; add when windows_native enforcement lands (P4)
fn check_file_path(path: &str, glob: bool) -> Result<(), &'static str> {
    let Some(rest) = path.strip_prefix('/') else {
        return Err("must be an absolute path starting with '/'");
    };
    if rest.is_empty() {
        return Err("must name a path below '/'");
    }
    let mut segments = rest.split('/').peekable();
    let mut globstars = 0;
    while let Some(segment) = segments.next() {
        let is_last = segments.peek().is_none();
        if segment.is_empty() {
            return Err("must not contain empty segments ('//' or a trailing '/')");
        }
        if segment == "." || segment == ".." {
            return Err("must not contain '.' or '..' segments");
        }
        if segment == "**" && (glob || is_last) {
            globstars += 1;
            continue;
        }
        if !glob {
            if segment.contains(FORBIDDEN_SEGMENT_CHARS) {
                return Err(
                    "segments must not contain '*', '?', '[', ']', '{', '}' or '\\' (only a final '**' is allowed)",
                );
            }
        } else if segment.contains(['?', '[', ']', '{', '}', '\\']) {
            return Err("segments must not contain '?', '[', ']', '{', '}' or '\\'");
        } else if segment.matches('*').count() > MAX_STARS_PER_SEGMENT {
            return Err("a segment must contain at most 4 '*'");
        }
    }
    if globstars > MAX_GLOBSTARS {
        return Err("must contain at most 4 '**' segments");
    }
    Ok(())
}

fn check_network_target(target: &str) -> Result<(), &'static str> {
    // shortcut: IPv6 literals unsupported, add when a network rule needs them
    if target.matches(':').count() > 1 || target.contains(['[', ']']) {
        return Err("IPv6 literals are not supported");
    }
    let (host, port) = match target.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (target, None),
    };
    check_host(host)?;
    port.map_or(Ok(()), check_port)
}

fn check_host(host: &str) -> Result<(), &'static str> {
    if host.len() > MAX_HOST_BYTES {
        return Err("host must be at most 253 bytes");
    }
    let labels = match host.strip_prefix("*.") {
        Some(rest) if !rest.contains('.') => {
            return Err("wildcard must be '*.' followed by at least two labels");
        }
        Some(rest)
            if rest
                .rsplit('.')
                .next()
                .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit())) =>
        {
            return Err("wildcard must not cover a numeric last label");
        }
        Some(rest) => rest,
        None => host,
    };
    if labels.split('.').all(is_host_label) {
        Ok(())
    } else {
        Err(
            "host labels must be 1-63 characters of a-z, 0-9 or '-', without leading or trailing '-'",
        )
    }
}

fn is_host_label(label: &str) -> bool {
    (1..=MAX_LABEL_BYTES).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn check_port(port: &str) -> Result<(), &'static str> {
    // Rejects signs and leading zeros, which u16::from_str would otherwise accept.
    let canonical = port.bytes().all(|b| b.is_ascii_digit()) && !port.starts_with('0');
    match port.parse::<u16>() {
        Ok(_) if canonical => Ok(()),
        _ => Err("port must be a decimal number from 1 to 65535 without leading zeros"),
    }
}

fn check_program(name: &str) -> Result<(), &'static str> {
    if is_token(name, MAX_PROGRAM_BYTES, b"._+-") && !is_dot_name(name) {
        Ok(())
    } else {
        Err(
            "program name must be 1-255 characters of A-Z, a-z, 0-9, '.', '_', '+', '-' (not '.' or '..')",
        )
    }
}

fn check_mcp_target(target: &str) -> Result<(), &'static str> {
    let valid = target.split_once('/').is_some_and(|(server, tool)| {
        is_token(server, MAX_MCP_PART_BYTES, b"_-")
            && (tool == "*" || (is_token(tool, MAX_MCP_PART_BYTES, b"_.-") && !is_dot_name(tool)))
    });
    if valid {
        Ok(())
    } else {
        Err(
            "must be 'server/tool' with exactly one '/': server is 1-128 of A-Z, a-z, 0-9, '_', '-'; tool is '*' or 1-128 of A-Z, a-z, 0-9, '_', '.', '-' (not '.' or '..')",
        )
    }
}

fn check_secret_name(name: &str) -> Result<(), &'static str> {
    if is_token(name, MAX_SECRET_BYTES, b"_.-") && !is_dot_name(name) {
        Ok(())
    } else {
        Err(
            "secret name must be 1-255 characters of A-Z, a-z, 0-9, '_', '.', '-' (not '.' or '..')",
        )
    }
}

/// Format characters (general category Cf) that hide text or reorder it on screen.
/// Explicit ranges, not the full Cf table: bidi controls, zero-width and invisible characters, Unicode tags.
fn is_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

/// Length in bytes, which equals the character count because only ASCII is allowed.
fn is_token(value: &str, max_len: usize, extra: &[u8]) -> bool {
    (1..=max_len).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}

fn is_dot_name(value: &str) -> bool {
    value == "." || value == ".."
}

#[cfg(test)]
mod tests {
    use super::*;
    use sentinel_types::Effect;

    #[test]
    fn limit_messages_state_their_constants() {
        let cases = [
            (check_name(&"a".repeat(MAX_NAME_CHARS + 1)), MAX_NAME_CHARS),
            (
                check_description(&"a".repeat(MAX_DESCRIPTION_CHARS + 1)),
                MAX_DESCRIPTION_CHARS,
            ),
            (check_host(&"a".repeat(MAX_HOST_BYTES + 1)), MAX_HOST_BYTES),
            (
                check_host(&format!("{}.com", "a".repeat(MAX_LABEL_BYTES + 1))),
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
                check_program(&"a".repeat(MAX_PROGRAM_BYTES + 1)),
                MAX_PROGRAM_BYTES,
            ),
            (
                check_secret_name(&"a".repeat(MAX_SECRET_BYTES + 1)),
                MAX_SECRET_BYTES,
            ),
            (
                check_mcp_target(&"a".repeat(MAX_MCP_PART_BYTES + 1)),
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
