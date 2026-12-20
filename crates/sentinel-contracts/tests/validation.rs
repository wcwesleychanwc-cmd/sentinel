//! Validation tests for sentinel-contracts: table-driven, exhaustive edge cases.
//! All values are synthetic.

use sentinel_contracts::{
    check_create_contract, validate_contract, validate_resource, validate_rule_resource,
};
use sentinel_types::{
    ActionKind, CreateContractRequest, Effect, ErrorCode, ErrorEnvelope, PolicyRuleInput,
    ValidateContractRequest, ValidationError,
};
use serde_json::Value;

const AGENT_ID: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const FILE_KINDS: [ActionKind; 3] = [
    ActionKind::FileRead,
    ActionKind::FileWrite,
    ActionKind::FileDelete,
];
const ALL_KINDS: [ActionKind; 7] = [
    ActionKind::FileRead,
    ActionKind::FileWrite,
    ActionKind::FileDelete,
    ActionKind::ShellExec,
    ActionKind::NetworkConnect,
    ActionKind::McpCall,
    ActionKind::SecretAccess,
];

const FILE_VALID: &[&str] = &[
    "/ws/src/**",
    "/**",
    "/ws/café.txt",
    "/ws",
    "/ws/a",
    "/ws/.hidden",
    "/ws/...",
    "/ws/a b/c",
    "/ws/src/main.rs",
    "/ws/a.b/c-d_e",
];
const FILE_INVALID: &[&str] = &[
    "",
    "/",
    "ws/a",
    "/ws//a",
    "/ws/a/",
    "/ws/../etc",
    "/ws/./a",
    "/ws/*.rs",
    "/ws/**/a",
    "/ws/a**",
    "/ws/a?",
    "C:\\x",
    "C:/x",
    "/ws/a\u{0}b",
    " /ws/a",
    "/ws/a ",
    "/ws/[ab]",
    "/ws/{a}",
    "/ws\\a",
    "/ws/**/",
    "/..",
    "/ws/a\n",
];

const NETWORK_VALID: &[&str] = &[
    "example.com",
    "example.com:443",
    "*.example.com",
    "*.example.com:8080",
    "127.0.0.1",
    "127.0.0.1:65535",
    "a",
    "a-b.c-d.example",
    "localhost:1",
    "xn--caf-dma.example",
];
const NETWORK_INVALID: &[&str] = &[
    "",
    "Example.com",
    "*.com",
    "*.0.0.1",
    "*.example.123:443",
    "a.*.com",
    "*",
    "*.",
    ".",
    "-a.com",
    "a-.com",
    "a..com",
    "example.com.",
    "example.com:0",
    "example.com:65536",
    "example.com:-1",
    "example.com:+80",
    "example.com:080",
    "example.com:",
    ":443",
    "http://example.com",
    "user@example.com",
    "example.com/path",
    "[::1]:443",
    "::1",
    "a:b:c",
    "exa mple.com",
    "*.example.com:0443",
    "café.example",
    "a_b.com",
];

const SHELL_VALID: &[&str] = &[
    "git",
    "node",
    "python3.12",
    "g++",
    "my-tool_v2",
    "a",
    "x+y",
    ".hidden",
    "A",
];
const SHELL_INVALID: &[&str] = &[
    "",
    ".",
    "..",
    "/bin/sh",
    "git status",
    "*",
    "ls *",
    "git --version",
    "a;b",
    "$(id)",
    "a|b",
    "a\\b",
    "café",
    "a=b",
    "a:b",
    "`x`",
    "rm\u{0}",
    "a/",
];

const MCP_VALID: &[&str] = &[
    "github/search",
    "fs/*",
    "my_server-1/tool.v2",
    "a/b",
    "A-Z_0/Tool",
    "srv/read.file",
    "mcp-server_01/get-issue.v2",
    "0/0",
];
const MCP_INVALID: &[&str] = &[
    "",
    "github",
    "github/",
    "/search",
    "github/search/extra",
    "github//search",
    "*/search",
    "*",
    "*/*",
    "github/**",
    "github/sea*",
    "github/search?",
    "git hub/search",
    "github/search:x",
    "github/sé",
    "github/ *",
    "github/.",
    "github/..",
];

const SECRET_VALID: &[&str] = &[
    "API_KEY",
    "github.token",
    "db-password_2",
    "a",
    "A.B-C_d",
    "SECRET",
    "x.y.z",
    "_",
];
const SECRET_INVALID: &[&str] = &[
    "",
    "*",
    "API_*",
    "API KEY",
    "api/key",
    "a:b",
    "../etc",
    "ключ",
    "a?",
    "a\\b",
    "{x}",
    "API_KEY\n",
    "a\u{0}",
    "a=b",
    "a+b",
    ".",
    "..",
];

fn rule(action_kind: ActionKind, resource: &str) -> PolicyRuleInput {
    PolicyRuleInput {
        effect: Effect::Allow,
        action_kind,
        resource: resource.to_owned(),
        description: None,
        enabled: true,
    }
}

fn contract(rules: Vec<PolicyRuleInput>) -> ValidateContractRequest {
    ValidateContractRequest {
        agent_id: AGENT_ID.to_owned(),
        name: "Synthetic contract".to_owned(),
        rules,
    }
}

fn create(
    user_confirmed: bool,
    intent: Option<String>,
    rules: Vec<PolicyRuleInput>,
) -> CreateContractRequest {
    CreateContractRequest {
        agent_id: AGENT_ID.to_owned(),
        name: "Synthetic contract".to_owned(),
        rules,
        intent,
        user_confirmed,
    }
}

fn error_paths(req: &ValidateContractRequest) -> Vec<String> {
    validate_contract(req)
        .errors
        .into_iter()
        .map(|e| e.path)
        .collect()
}

fn details_errors(err: &ErrorEnvelope) -> Vec<ValidationError> {
    let list = err
        .details
        .as_ref()
        .and_then(|d| d.get("errors"))
        .cloned()
        .unwrap_or(Value::Null);
    serde_json::from_value(list).expect("details.errors must be a ValidationError list")
}

fn assert_resource_table(kind: ActionKind, valid: &[&str], invalid: &[&str]) {
    for value in valid {
        assert!(
            validate_resource(kind, value).is_ok(),
            "{kind:?} should accept {value:?}"
        );
    }
    for value in invalid {
        assert!(
            validate_resource(kind, value).is_err(),
            "{kind:?} should reject {value:?}"
        );
    }
}

/// The contracts validator and the evaluator's grammar are one: every vector gets the same verdict.
#[test]
fn contracts_and_policy_grammar_agree() {
    let tables: [(&[ActionKind], &[&str], &[&str]); 5] = [
        (&FILE_KINDS, FILE_VALID, FILE_INVALID),
        (
            &[ActionKind::NetworkConnect],
            NETWORK_VALID,
            NETWORK_INVALID,
        ),
        (&[ActionKind::ShellExec], SHELL_VALID, SHELL_INVALID),
        (&[ActionKind::McpCall], MCP_VALID, MCP_INVALID),
        (&[ActionKind::SecretAccess], SECRET_VALID, SECRET_INVALID),
    ];
    let drift: &[(ActionKind, &str)] = &[
        (ActionKind::NetworkConnect, "*.0.1"),
        (ActionKind::NetworkConnect, "*.example.123:443"),
        (ActionKind::FileRead, "/ws/a\u{2065}b"),
        (ActionKind::SecretAccess, "KEY\u{2065}"),
        // Glob forms: valid for deny and approval only, and each glob limit.
        (ActionKind::FileRead, "/ws/**/.env"),
        (ActionKind::FileRead, "/ws/a*b*c*d*e"),
        (ActionKind::FileRead, "/ws/a*b*c*d*e*f"),
        (ActionKind::FileRead, "/**/a/**/b/**/c/**"),
        (ActionKind::FileRead, "/**/**/**/**/**"),
        (ActionKind::FileRead, "/ws/a?"),
        (ActionKind::FileRead, "/ws/[a]"),
        (ActionKind::FileRead, "/ws/a\\b"),
        (ActionKind::FileRead, "/ws/**/"),
        (ActionKind::SecretAccess, "A*"),
    ];
    let mut cases: Vec<(ActionKind, &str)> = drift.to_vec();
    for (kinds, valid, invalid) in tables {
        for &kind in kinds {
            cases.extend(valid.iter().chain(invalid).map(|v| (kind, *v)));
        }
    }
    for (kind, value) in cases {
        assert_eq!(
            validate_resource(kind, value).is_ok(),
            sentinel_policy::pattern::valid_pattern(kind, value),
            "{kind:?} disagrees on {value:?}"
        );
        for effect in [Effect::Allow, Effect::Deny, Effect::RequireApproval] {
            assert_eq!(
                validate_rule_resource(kind, effect, value).is_ok(),
                sentinel_policy::pattern::valid_rule_pattern(kind, effect, value),
                "{kind:?} {effect:?} disagrees on {value:?}"
            );
        }
    }
    // An allow rule with a glob is rejected, and a deny rule with the same glob is accepted.
    assert!(validate_rule_resource(ActionKind::FileRead, Effect::Allow, "/ws/**/.env").is_err());
    assert!(validate_rule_resource(ActionKind::FileRead, Effect::Deny, "/ws/**/.env").is_ok());
    assert!(validate_rule_resource(ActionKind::FileRead, Effect::Deny, "/ws/a*b*c*d*e*f").is_err());
    for (kind, value) in drift {
        assert!(validate_resource(*kind, value).is_err(), "{value:?}");
    }
}

#[test]
fn file_resources_follow_path_rules() {
    for kind in FILE_KINDS {
        assert_resource_table(kind, FILE_VALID, FILE_INVALID);
    }
}

#[test]
fn network_resources_follow_host_and_port_rules() {
    assert_resource_table(ActionKind::NetworkConnect, NETWORK_VALID, NETWORK_INVALID);
}

#[test]
fn shell_exec_accepts_program_names_only() {
    assert_resource_table(ActionKind::ShellExec, SHELL_VALID, SHELL_INVALID);
}

#[test]
fn mcp_call_requires_server_slash_tool() {
    assert_resource_table(ActionKind::McpCall, MCP_VALID, MCP_INVALID);
}

#[test]
fn secret_access_accepts_names_without_wildcards() {
    assert_resource_table(ActionKind::SecretAccess, SECRET_VALID, SECRET_INVALID);
}

#[test]
fn file_path_length_boundary_is_4096_bytes() {
    let at_limit = format!("/{}", "a".repeat(4095));
    let over_limit = format!("/{}", "a".repeat(4096));
    assert!(validate_resource(ActionKind::FileRead, &at_limit).is_ok());
    assert!(validate_resource(ActionKind::FileRead, &over_limit).is_err());
}

#[test]
fn file_path_length_is_counted_in_bytes() {
    // Each 'é' is 2 bytes: "/" + 2047 'é' + "a" is 4096 bytes; one more byte is over.
    let at_limit = format!("/{}a", "é".repeat(2047));
    let over_limit = format!("/{}ab", "é".repeat(2047));
    assert_eq!(at_limit.len(), 4096);
    assert!(validate_resource(ActionKind::FileRead, &at_limit).is_ok());
    assert!(validate_resource(ActionKind::FileRead, &over_limit).is_err());
}

#[test]
fn host_length_boundary_is_253_bytes() {
    let label = "a".repeat(63);
    let at_limit = format!("{label}.{label}.{label}.{}", "a".repeat(61));
    let over_limit = format!("{label}.{label}.{label}.{}", "a".repeat(62));
    assert_eq!(at_limit.len(), 253);
    assert!(validate_resource(ActionKind::NetworkConnect, &at_limit).is_ok());
    assert!(validate_resource(ActionKind::NetworkConnect, &over_limit).is_err());
}

#[test]
fn host_label_length_boundary_is_63_bytes() {
    let at_limit = format!("{}.com", "a".repeat(63));
    let over_limit = format!("{}.com", "a".repeat(64));
    assert!(validate_resource(ActionKind::NetworkConnect, &at_limit).is_ok());
    assert!(validate_resource(ActionKind::NetworkConnect, &over_limit).is_err());
}

#[test]
fn shell_and_secret_names_are_limited_to_255_bytes() {
    let at_limit = "a".repeat(255);
    let over_limit = "a".repeat(256);
    for kind in [ActionKind::ShellExec, ActionKind::SecretAccess] {
        assert!(validate_resource(kind, &at_limit).is_ok(), "{kind:?}");
        assert!(validate_resource(kind, &over_limit).is_err(), "{kind:?}");
    }
}

#[test]
fn mcp_parts_are_limited_to_128_bytes() {
    let at_limit = "a".repeat(128);
    let over_limit = "a".repeat(129);
    let server_ok = format!("{at_limit}/tool");
    let server_over = format!("{over_limit}/tool");
    let tool_ok = format!("srv/{at_limit}");
    let tool_over = format!("srv/{over_limit}");
    assert!(validate_resource(ActionKind::McpCall, &server_ok).is_ok());
    assert!(validate_resource(ActionKind::McpCall, &server_over).is_err());
    assert!(validate_resource(ActionKind::McpCall, &tool_ok).is_ok());
    assert!(validate_resource(ActionKind::McpCall, &tool_over).is_err());
}

#[test]
fn validate_contract_collects_every_error_with_exact_paths() {
    let req = ValidateContractRequest {
        agent_id: "agt_short".to_owned(),
        name: String::new(),
        rules: vec![
            rule(ActionKind::FileRead, "ws/a"),
            rule(ActionKind::ShellExec, "git"),
            PolicyRuleInput {
                description: Some("bad\ndescription".to_owned()),
                ..rule(ActionKind::NetworkConnect, "example.com")
            },
            rule(ActionKind::FileRead, "/ws/a"),
        ],
    };
    let resp = validate_contract(&req);
    assert!(!resp.valid);
    let paths: Vec<&str> = resp.errors.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "agentId",
            "name",
            "rules[0].resource",
            "rules[2].description"
        ]
    );
    assert!(
        resp.errors
            .iter()
            .all(|e| e.code == ErrorCode::ContractInvalid)
    );
}

#[test]
fn validate_contract_reports_resource_path_at_any_index() {
    let rules = vec![
        rule(ActionKind::FileRead, "/ws/a"),
        rule(ActionKind::FileRead, "/ws/b"),
        rule(ActionKind::FileRead, "/ws/c"),
        rule(ActionKind::FileRead, "/ws/*"),
    ];
    assert_eq!(error_paths(&contract(rules)), ["rules[3].resource"]);
}

#[test]
fn empty_rules_are_valid() {
    let resp = validate_contract(&contract(Vec::new()));
    assert!(resp.valid);
    assert!(resp.errors.is_empty());
}

#[test]
fn rules_limit_is_1000() {
    let at_limit = vec![rule(ActionKind::FileRead, "/ws/a"); 1000];
    assert!(validate_contract(&contract(at_limit)).valid);

    let over_limit = vec![rule(ActionKind::FileRead, "/ws/a"); 1001];
    assert_eq!(error_paths(&contract(over_limit)), ["rules"]);
}

#[test]
fn rules_over_limit_stop_before_rules_are_validated() {
    // Every rule is invalid, so validating them would add 1001 more errors.
    let over_limit = vec![rule(ActionKind::FileRead, "ws/bad"); 1001];
    assert_eq!(error_paths(&contract(over_limit)), ["rules"]);
}

#[test]
fn agent_id_follows_prefix_and_crockford_rules() {
    let body = |b: &str| format!("agt_{b}");
    let valid = [
        AGENT_ID.to_owned(),
        body(&"0".repeat(26)),
        body(&"Z".repeat(26)),
    ];
    let invalid = [
        body(&"I".repeat(26)),
        body(&"L".repeat(26)),
        body(&"O".repeat(26)),
        body(&"U".repeat(26)),
        body(&"a".repeat(26)),
        body(&"0".repeat(25)),
        body(&"0".repeat(27)),
        format!("ses_{}", "0".repeat(26)),
        format!("agt-{}", "0".repeat(26)),
        format!("AGT_{}", "0".repeat(26)),
        format!("agt_{}é", "0".repeat(25)),
        format!(" agt_{}", "0".repeat(26)),
        format!("agt_{}\n", "0".repeat(26)),
        "agt_".to_owned(),
        String::new(),
    ];
    for id in &valid {
        let req = ValidateContractRequest {
            agent_id: id.clone(),
            ..contract(Vec::new())
        };
        assert!(validate_contract(&req).valid, "should accept {id:?}");
    }
    for id in &invalid {
        let req = ValidateContractRequest {
            agent_id: id.clone(),
            ..contract(Vec::new())
        };
        assert_eq!(error_paths(&req), ["agentId"], "should reject {id:?}");
    }
}

#[test]
fn name_rules_trim_length_and_control_characters() {
    let valid = [
        "Synthetic contract".to_owned(),
        "a".to_owned(),
        " padded ".to_owned(),
        "Ünïcödé".to_owned(),
        "é".repeat(200),
    ];
    let invalid = [
        String::new(),
        "   ".to_owned(),
        "\t".to_owned(),
        "a\nb".to_owned(),
        "a\u{0}".to_owned(),
        "a\u{7f}".to_owned(),
        "x".repeat(201),
        "é".repeat(201),
    ];
    for name in &valid {
        let req = ValidateContractRequest {
            name: name.clone(),
            ..contract(Vec::new())
        };
        assert!(validate_contract(&req).valid, "should accept {name:?}");
    }
    for name in &invalid {
        let req = ValidateContractRequest {
            name: name.clone(),
            ..contract(Vec::new())
        };
        assert_eq!(error_paths(&req), ["name"], "should reject {name:?}");
    }
}

#[test]
fn description_rules_length_and_control_characters() {
    let valid = [
        None,
        Some(String::new()),
        Some("ok".to_owned()),
        Some("é".repeat(500)),
    ];
    let invalid = [
        Some("x".repeat(501)),
        Some("é".repeat(501)),
        Some("a\tb".to_owned()),
        Some("a\u{0}".to_owned()),
        Some("line\nbreak".to_owned()),
    ];
    for description in valid {
        let req = contract(vec![PolicyRuleInput {
            description,
            ..rule(ActionKind::FileRead, "/ws/a")
        }]);
        assert!(
            validate_contract(&req).valid,
            "{:?}",
            req.rules[0].description
        );
    }
    for description in invalid {
        let req = contract(vec![PolicyRuleInput {
            description,
            ..rule(ActionKind::FileRead, "/ws/a")
        }]);
        assert_eq!(error_paths(&req), ["rules[0].description"]);
    }
}

#[test]
fn check_create_contract_requires_approval_before_validity() {
    let mut req = create(false, None, vec![rule(ActionKind::FileRead, "ws/bad")]);
    req.agent_id = "bad".to_owned();
    let err = check_create_contract(&req).expect_err("unconfirmed must fail");
    assert_eq!(err.code, ErrorCode::ApprovalRequired);
    assert!(err.details.is_none());
}

#[test]
fn check_create_contract_invalid_returns_contract_invalid_with_errors() {
    let mut req = create(true, None, vec![rule(ActionKind::FileRead, "ws/bad")]);
    req.agent_id = "bad".to_owned();
    let err = check_create_contract(&req).expect_err("invalid contract must fail");
    assert_eq!(err.code, ErrorCode::ContractInvalid);
    assert_eq!(err.message, "contract failed validation");
    let errors = details_errors(&err);
    let paths: Vec<&str> = errors.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, ["agentId", "rules[0].resource"]);
    assert!(errors.iter().all(|e| e.code == ErrorCode::ContractInvalid));
}

#[test]
fn check_create_contract_valid_is_ok() {
    let req = create(
        true,
        Some("Read the workspace".to_owned()),
        vec![rule(ActionKind::FileRead, "/ws/**")],
    );
    assert!(check_create_contract(&req).is_ok());
}

#[test]
fn check_create_contract_intent_length_boundary_is_4000_characters() {
    let at_limit = create(true, Some("é".repeat(4000)), Vec::new());
    assert!(check_create_contract(&at_limit).is_ok());

    let over_limit = create(true, Some("é".repeat(4001)), Vec::new());
    let err = check_create_contract(&over_limit).expect_err("intent over 4000 must fail");
    assert_eq!(err.code, ErrorCode::ContractInvalid);
    let errors = details_errors(&err);
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].path, "intent");
}

#[test]
fn check_create_contract_collects_intent_error_with_other_errors() {
    let intent = format!("Synthetic intent {}", "a".repeat(4000));
    let mut req = create(
        true,
        Some(intent),
        vec![rule(ActionKind::FileRead, "/ws/*")],
    );
    req.agent_id = "bad".to_owned();
    let err = check_create_contract(&req).expect_err("must fail");
    assert_eq!(details_errors(&err).len(), 3);
}

#[test]
fn check_create_contract_approval_wins_over_intent_length() {
    let req = create(false, Some("a".repeat(5000)), Vec::new());
    let err = check_create_contract(&req).expect_err("unconfirmed must fail");
    assert_eq!(err.code, ErrorCode::ApprovalRequired);
}

#[test]
fn validate_resource_never_panics_on_nasty_input() {
    let mut inputs: Vec<String> = [
        "",
        "/",
        "//",
        "\u{202E}",
        "🙂",
        "🙂.example.com",
        "%2e%2e",
        "%00",
        "%2F",
        "..",
        ".",
        "***",
        "*",
        ":",
        ":0",
        ":65536",
        "a:-1",
        "*.",
        "-a.com",
        "a-.com",
        "a..b",
        "a b",
        "\0",
        "\n",
        "\t",
        " ",
        "/ws/a\0b",
        "C:\\x",
        "\\\\server\\share",
        "~/.ssh/id_rsa",
        "/ws//a",
        "/ws/a/",
        "a/b/c",
        "http://example.com",
        "user@example.com",
        "[::1]:443",
        "::1",
        "*.*.com",
        "a.*.com",
        "0",
        "00",
        "+80",
        "65535",
        "é",
        "/é",
        "/ws/..",
        "/..",
        "\u{FFFD}",
        "\u{00A0}a",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    inputs.push("a".repeat(10_000));
    inputs.push("a".repeat(4096));
    inputs.push(format!("/{}", "a".repeat(4096)));
    inputs.push(format!("{}.com", "a".repeat(64)));
    inputs.push(format!(
        "{l}.{l}.{l}.{t}",
        l = "a".repeat(63),
        t = "a".repeat(62)
    ));

    for kind in ALL_KINDS {
        for input in &inputs {
            let _ = validate_resource(kind, input);
        }
    }
}

#[test]
fn validate_resource_rejects_obvious_nasty_input_for_every_kind() {
    let everywhere_invalid = [
        "", "/", "\u{202E}", "🙂", "%2e%2e", "***", ":", ":0", ":65536", "a:-1", "*.", "\0", "\n",
        "\t", " ", "*", "..", ".", "a/b/c",
    ];
    for kind in ALL_KINDS {
        for input in everywhere_invalid {
            assert!(
                validate_resource(kind, input).is_err(),
                "{kind:?} should reject {input:?}"
            );
        }
    }
    let long = "a".repeat(10_000);
    for kind in ALL_KINDS {
        assert!(
            validate_resource(kind, &long).is_err(),
            "{kind:?} long input"
        );
    }
}

#[test]
fn format_characters_are_rejected_in_resources_names_and_descriptions() {
    // Bidi overrides and zero-width characters make a rule read differently from what is enforced.
    let resources = contract(vec![
        rule(ActionKind::FileRead, "/ws/a\u{202E}gpj.exe"),
        rule(ActionKind::FileRead, "/ws/\u{200B}.env"),
    ]);
    assert_eq!(
        error_paths(&resources),
        ["rules[0].resource", "rules[1].resource"]
    );

    let name = ValidateContractRequest {
        name: "Synthetic\u{202E}contract".to_owned(),
        ..contract(Vec::new())
    };
    assert_eq!(error_paths(&name), ["name"]);

    let description = contract(vec![PolicyRuleInput {
        description: Some("read\u{200B}only".to_owned()),
        ..rule(ActionKind::FileRead, "/ws/a")
    }]);
    assert_eq!(error_paths(&description), ["rules[0].description"]);
}

#[test]
fn format_character_range_edges_are_exact() {
    // Range endpoints are rejected; the code points just outside them are accepted.
    let rejected = [
        '\u{00AD}',
        '\u{061C}',
        '\u{180E}',
        '\u{200B}',
        '\u{200F}',
        '\u{202A}',
        '\u{202E}',
        '\u{2060}',
        '\u{206F}',
        '\u{FEFF}',
        '\u{FFF9}',
        '\u{FFFB}',
        '\u{E0001}',
        '\u{E0020}',
        '\u{E007F}',
    ];
    let accepted = [
        '\u{00AC}',
        '\u{00AE}',
        '\u{200A}',
        '\u{2010}',
        '\u{2070}',
        '\u{FFF8}',
        '\u{FFFC}',
        '\u{E0080}',
    ];
    for c in rejected {
        let name = format!("a{c}b");
        assert!(
            validate_resource(ActionKind::FileRead, &format!("/ws/{name}")).is_err(),
            "{c:?}"
        );
    }
    for c in accepted {
        let name = format!("a{c}b");
        assert!(
            validate_resource(ActionKind::FileRead, &format!("/ws/{name}")).is_ok(),
            "{c:?}"
        );
    }
}

#[test]
fn format_characters_match_policy_evaluator_list() {
    // Contracts must reject at least every format character the evaluator rejects (PR #23).
    for c in [
        '\u{0600}',
        '\u{0605}',
        '\u{06DD}',
        '\u{070F}',
        '\u{08E2}',
        '\u{110BD}',
        '\u{110CD}',
    ] {
        let path = format!("/ws/a{c}b");
        assert!(
            validate_resource(ActionKind::FileRead, &path).is_err(),
            "U+{:04X}",
            c as u32
        );
    }
}

/// Shared with `sentinel-contracts` (tests/validation.rs). Both tables must stay identical.
/// (pattern, valid for deny and require_approval, valid for allow)
const FILE_PATTERN_TABLE: &[(&str, bool, bool)] = &[
    ("/ws/a/b", true, true),
    ("/ws/**", true, true),
    ("/**", true, true),
    ("/ws/**/.env", true, false),
    ("/ws/**/*.pem", true, false),
    ("/ws/**/**/x", true, false),
    ("/**/a/**/b/**/c/**", true, false),
    ("/ws/*", true, false),
    ("/ws/a*b*c", true, false),
    ("/ws/.*", true, false),
    ("/ws/**x/*", true, false),
    ("/ws/****", true, false),
    ("/ws/a*b*c*d*e", true, false),
    ("/**/**/**/**/**", false, false),
    ("/ws/a*b*c*d*e*f", false, false),
    ("/ws/?", false, false),
    ("/ws/[a]", false, false),
    ("/ws/{a,b}", false, false),
    ("/ws/a\\b", false, false),
    ("ws/**", false, false),
    ("/ws/../**", false, false),
    ("/ws/./**", false, false),
    ("/ws//a", false, false),
    ("/ws/", false, false),
    ("//**", false, false),
    ("/", false, false),
    ("", false, false),
    (" /ws/**", false, false),
    ("/ws/**/a\u{200b}", false, false),
    ("/ws/**/a\u{0}", false, false),
];

#[test]
fn file_pattern_table_by_effect() {
    for (p, deny_ok, allow_ok) in FILE_PATTERN_TABLE {
        for effect in [Effect::Deny, Effect::RequireApproval] {
            let got = validate_rule_resource(ActionKind::FileWrite, effect, p).is_ok();
            assert_eq!(got, *deny_ok, "{effect:?} {p:?}");
        }
        let got = validate_rule_resource(ActionKind::FileWrite, Effect::Allow, p).is_ok();
        assert_eq!(got, *allow_ok, "allow {p:?}");
        assert_eq!(
            validate_resource(ActionKind::FileWrite, p).is_ok(),
            *allow_ok
        );
    }
}

#[test]
fn globs_are_only_for_file_kinds() {
    for (kind, p) in [
        (ActionKind::SecretAccess, "A*"),
        (ActionKind::ShellExec, "c*"),
        (ActionKind::McpCall, "s/t*"),
    ] {
        assert!(
            validate_rule_resource(kind, Effect::Deny, p).is_err(),
            "{p}"
        );
    }
}

#[test]
fn validate_contract_applies_glob_syntax_by_effect() {
    let mut deny = rule(ActionKind::FileRead, "/ws/**/.env");
    deny.effect = Effect::Deny;
    let allow = rule(ActionKind::FileRead, "/ws/**/.env");
    let paths = error_paths(&contract(vec![deny, allow]));
    assert_eq!(paths, ["rules[1].resource"]);
}
