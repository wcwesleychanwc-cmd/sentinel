//! Template proposal tests for sentinel-contracts (P2-D1-04). All values are synthetic.

use sentinel_contracts::{TEMPLATES, propose_from_template, validate_contract, validate_resource};
use sentinel_types::{
    ActionKind, ContractStatus, DefaultEffect, Effect, ErrorCode, ErrorEnvelope,
    GenerateProposedContractRequest, PolicyRuleInput, ProposalSource, Provenance, SecurityContract,
    ValidateContractRequest,
};

const AGENT_ID: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const WS: &str = "/synthetic/ws";
const NOW: &str = "2026-12-20T00:00:00Z";
/// Marker that must never reach a proposal's names, descriptions, resources or intent.
const MARKER: &str = "zqmarker7f3a";

/// Intent to expected template name. Each template is covered, and the fallback has no keywords.
const SELECTION: &[(&str, &str)] = &[
    ("", "Read-only workspace"),
    ("   ", "Read-only workspace"),
    ("Summarize the design notes", "Read-only workspace"),
    ("Explain the contest results", "Read-only workspace"),
    ("Explain the fixtures", "Read-only workspace"),
    ("Research async patterns", "Web research"),
    ("Read the docs", "Web research"),
    ("Look up the web API", "Web research"),
    ("Refactor the parser", "Edit workspace"),
    ("FIX the crash", "Edit workspace"),
    ("implementing the importer", "Edit workspace"),
    ("Run the tests", "Run tests"),
    ("build the release", "Run tests"),
    ("TESTING the parser", "Run tests"),
    ("fix the failing test", "Edit workspace"),
    ("research and build", "Web research"),
    ("fix the docs", "Web research"),
];

fn request(intent: &str) -> GenerateProposedContractRequest {
    GenerateProposedContractRequest {
        agent_id: AGENT_ID.to_owned(),
        intent: intent.to_owned(),
        engine: None,
        cloud_provider: None,
        consent_to_send_intent: None,
    }
}

/// Proposal with counter-based ids, so the output is deterministic.
fn propose(intent: &str) -> SecurityContract {
    let mut n = 0;
    let mut ids = |prefix: &str| {
        n += 1;
        format!("{prefix}{n:026}")
    };
    propose_from_template(&request(intent), WS, &mut ids, NOW).expect("template proposal")
}

fn inputs(contract: &SecurityContract) -> Vec<PolicyRuleInput> {
    contract
        .rules
        .iter()
        .map(|rule| PolicyRuleInput {
            effect: rule.effect,
            action_kind: rule.action_kind,
            resource: rule.resource.clone(),
            description: rule.description.clone(),
            enabled: rule.enabled,
        })
        .collect()
}

fn reject(req: &GenerateProposedContractRequest, root: &str) -> ErrorEnvelope {
    let mut ids = |prefix: &str| format!("{prefix}0");
    propose_from_template(req, root, &mut ids, NOW).expect_err("request must be rejected")
}

#[test]
fn every_template_output_validates() {
    for (intent, name) in SELECTION {
        let contract = propose(intent);
        assert_eq!(contract.name, *name, "intent {intent:?}");
        let response = validate_contract(&ValidateContractRequest {
            agent_id: contract.agent_id.clone(),
            name: contract.name.clone(),
            rules: inputs(&contract),
        });
        assert!(response.valid, "{name}: {:?}", response.errors);
    }
}

#[test]
fn every_template_is_covered_by_the_selection_table() {
    for template in TEMPLATES {
        assert!(
            SELECTION.iter().any(|(_, name)| *name == template.name),
            "{} has no selection case",
            template.name
        );
    }
}

#[test]
fn each_keyword_selects_its_own_template() {
    // A keyword listed under two templates fails here, because the earlier one wins.
    for template in TEMPLATES {
        for keyword in template.keywords {
            assert_eq!(propose(keyword).name, template.name, "keyword {keyword:?}");
        }
    }
}

#[test]
fn selection_follows_the_keyword_table() {
    for (intent, name) in SELECTION {
        assert_eq!(propose(intent).name, *name, "intent {intent:?}");
    }
}

#[test]
fn fallback_is_read_only_least_privilege() {
    let contract = propose("summarize the design notes");
    let rules: Vec<(Effect, ActionKind, &str)> = contract
        .rules
        .iter()
        .map(|r| (r.effect, r.action_kind, r.resource.as_str()))
        .collect();
    assert_eq!(
        rules,
        [
            (Effect::Allow, ActionKind::FileRead, "/synthetic/ws/**"),
            (Effect::Deny, ActionKind::FileRead, "/synthetic/ws/.env"),
            (
                Effect::Deny,
                ActionKind::FileRead,
                "/synthetic/ws/.env.local"
            ),
            (
                Effect::Deny,
                ActionKind::FileRead,
                "/synthetic/ws/.env.development"
            ),
            (
                Effect::Deny,
                ActionKind::FileRead,
                "/synthetic/ws/.env.production"
            ),
            (
                Effect::Deny,
                ActionKind::FileRead,
                "/synthetic/ws/.env.test"
            ),
        ]
    );
}

#[test]
fn output_is_proposed_never_active() {
    for (intent, _) in SELECTION {
        let contract = propose(intent);
        assert_eq!(
            contract.status,
            ContractStatus::Proposed,
            "intent {intent:?}"
        );
        assert_ne!(contract.status, ContractStatus::Active);
        assert_eq!(contract.proposal_source, Some(ProposalSource::Template));
        assert_eq!(contract.default_effect, DefaultEffect::Deny);
        assert_eq!(contract.provenance, Provenance::Real);
        assert_eq!(contract.approved_at, None);
        assert_eq!(contract.created_at, NOW);
        assert_eq!(contract.updated_at, NOW);
    }
}

#[test]
fn same_input_gives_same_output_and_ids_are_requested_in_order() {
    let run = || {
        let mut calls = Vec::new();
        let mut ids = |prefix: &str| {
            calls.push(prefix.to_owned());
            format!("{prefix}{}", calls.len())
        };
        let contract = propose_from_template(&request("run the tests"), WS, &mut ids, NOW)
            .expect("template proposal");
        (contract, calls)
    };
    let (first, first_calls) = run();
    let (second, second_calls) = run();
    assert_eq!(first, second);
    assert_eq!(first_calls, second_calls);
    assert_eq!(first_calls.first().map(String::as_str), Some("ctr_"));
    assert_eq!(first_calls.len(), 1 + first.rules.len());
    assert!(first_calls[1..].iter().all(|prefix| prefix == "rul_"));
    assert!(first.rules.iter().all(|rule| rule.contract_id == first.id));
}

#[test]
fn intent_text_never_reaches_the_proposal() {
    let intent = format!("fix the parser {MARKER}");
    let contract = propose(&intent);
    assert_eq!(contract.name, "Edit workspace");
    assert_eq!(contract.intent, None);
    let json = serde_json::to_string(&contract).expect("contract serializes");
    assert!(!json.contains(MARKER), "intent leaked into the proposal");
    assert!(!json.contains("\"intent\""), "intent field must be absent");
}

#[test]
fn bad_workspace_root_is_invalid_argument_and_is_not_echoed() {
    let roots = [
        String::new(),
        "/".to_owned(),
        "relative/ws".to_owned(),
        "/ws/".to_owned(),
        "/ws//x".to_owned(),
        "/ws/../x".to_owned(),
        "/ws/./x".to_owned(),
        "/ws/*".to_owned(),
        "/ws/**".to_owned(),
        "/ws/src/**".to_owned(),
        " /ws".to_owned(),
        "/ws\n".to_owned(),
        "/ws/a\u{200B}b".to_owned(),
        "/ws/a\\b".to_owned(),
        "C:\\ws".to_owned(),
        format!("/{MARKER}/"),
    ];
    for root in &roots {
        let err = reject(&request("fix"), root);
        assert_eq!(err.code, ErrorCode::InvalidArgument, "root {root:?}");
        assert!(!err.message.contains(MARKER), "root echoed in message");
    }
}

#[test]
fn invalid_agent_id_is_invalid_argument() {
    let req = GenerateProposedContractRequest {
        agent_id: "agt_bad".to_owned(),
        intent: "fix the parser".to_owned(),
        engine: None,
        cloud_provider: None,
        consent_to_send_intent: None,
    };
    assert_eq!(reject(&req, WS).code, ErrorCode::InvalidArgument);
}

#[test]
fn no_template_allows_or_names_secret_access() {
    for (intent, _) in SELECTION {
        let contract = propose(intent);
        assert!(
            contract
                .rules
                .iter()
                .all(|rule| rule.action_kind != ActionKind::SecretAccess),
            "secret_access rule in {intent:?} proposal"
        );
    }
}

#[test]
fn edit_template_keeps_git_metadata_denied() {
    let contract = propose("fix the parser");
    let has = |effect: Effect, kind: ActionKind, resource: &str| {
        contract
            .rules
            .iter()
            .any(|r| r.effect == effect && r.action_kind == kind && r.resource == resource)
    };
    assert!(has(
        Effect::Deny,
        ActionKind::FileWrite,
        "/synthetic/ws/.git/**"
    ));
    assert!(has(
        Effect::Deny,
        ActionKind::FileDelete,
        "/synthetic/ws/.git/**"
    ));
}

#[test]
fn every_template_denies_root_env_files_for_each_allowed_file_action() {
    const SECRETS: &[&str] = &[
        ".env",
        ".env.local",
        ".env.development",
        ".env.production",
        ".env.test",
    ];
    for (intent, _) in SELECTION {
        let contract = propose(intent);
        for kind in [
            ActionKind::FileRead,
            ActionKind::FileWrite,
            ActionKind::FileDelete,
        ] {
            let allowed = contract
                .rules
                .iter()
                .any(|r| r.effect == Effect::Allow && r.action_kind == kind);
            if !allowed {
                continue;
            }
            for name in SECRETS {
                let path = format!("/synthetic/ws/{name}");
                assert!(
                    contract.rules.iter().any(|r| r.effect == Effect::Deny
                        && r.action_kind == kind
                        && r.resource == path),
                    "{}: {kind:?} {name} not denied",
                    contract.name
                );
            }
        }
    }
}

#[test]
fn dropped_secret_globs_are_not_valid_resource_syntax() {
    // Why the templates deny only the root .env: these forms fail validate_resource.
    for pattern in [
        "/synthetic/ws/.env.*",
        "/synthetic/ws/**/.env",
        "/synthetic/ws/**/.env.*",
        "/synthetic/ws/**/*.pem",
        "/synthetic/ws/**/*.key",
        "/synthetic/ws/**/id_rsa*",
        "/synthetic/ws/**/id_ed25519*",
    ] {
        assert!(
            validate_resource(ActionKind::FileRead, pattern).is_err(),
            "{pattern} was accepted"
        );
    }
}

#[test]
fn run_tests_shell_scope_allows_only_cargo() {
    let contract = propose("run the tests");
    let shell: Vec<(Effect, &str)> = contract
        .rules
        .iter()
        .filter(|r| r.action_kind == ActionKind::ShellExec)
        .map(|r| (r.effect, r.resource.as_str()))
        .collect();
    assert_eq!(
        shell,
        [
            (Effect::Allow, "cargo"),
            (Effect::RequireApproval, "npm"),
            (Effect::RequireApproval, "pnpm"),
            (Effect::RequireApproval, "git"),
        ]
    );
}
