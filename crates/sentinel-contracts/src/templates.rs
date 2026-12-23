//! Deterministic proposal templates for `generate_proposed_contract` (P2-D1-04).
//!
//! Pure functions. The intent only selects a template by keyword. Its text is never copied
//! into names, descriptions or resources, and the proposal does not store it.
//! Proposals are always `proposed` and never active. Only `create_contract` with `userConfirmed` activates a contract.

use sentinel_types::{
    ActionKind, ContractStatus, DefaultEffect, Effect, ErrorCode, ErrorEnvelope,
    GenerateProposedContractRequest, PolicyRule, PolicyRuleInput, ProposalSource, Provenance,
    SecurityContract, ValidateContractRequest,
};

use crate::{validate_contract, validate_resource};

/// A fixed starting point for a proposal. Rules are built from the workspace root.
pub struct Template {
    pub name: &'static str,
    /// Lowercase ASCII words. A word selects this template only when it matches a whole word of the intent.
    pub keywords: &'static [&'static str],
    rules: fn(&str) -> Vec<PolicyRuleInput>,
}

/// Priority order. The first template with a matching keyword wins. Least privilege comes first.
/// `READ_ONLY` has no keywords and is the fallback.
pub const TEMPLATES: &[Template] = &[WEB_RESEARCH, EDIT_WORKSPACE, RUN_TESTS, READ_ONLY];

const READ_ONLY: Template = Template {
    name: "Read-only workspace",
    keywords: &[],
    rules: read_only_rules,
};

const WEB_RESEARCH: Template = Template {
    name: "Web research",
    keywords: &["research", "docs", "documentation", "web"],
    rules: web_research_rules,
};

const EDIT_WORKSPACE: Template = Template {
    name: "Edit workspace",
    keywords: &[
        "edit",
        "editing",
        "fix",
        "fixes",
        "fixing",
        "refactor",
        "refactoring",
        "implement",
        "implementing",
    ],
    rules: edit_workspace_rules,
};

const RUN_TESTS: Template = Template {
    name: "Run tests",
    keywords: &["test", "tests", "testing", "build", "builds", "building"],
    rules: run_tests_rules,
};

fn rule(
    effect: Effect,
    action_kind: ActionKind,
    resource: impl Into<String>,
    description: &str,
) -> PolicyRuleInput {
    PolicyRuleInput {
        effect,
        action_kind,
        resource: resource.into(),
        description: Some(description.to_owned()),
        enabled: true,
    }
}

/// Secret files at the workspace root that every template denies.
const ROOT_SECRETS: &[&str] = &[
    ".env",
    ".env.local",
    ".env.development",
    ".env.production",
    ".env.test",
];

fn deny_root_secrets(
    ws: &str,
    action_kind: ActionKind,
) -> impl Iterator<Item = PolicyRuleInput> + '_ {
    ROOT_SECRETS.iter().map(move |name| {
        rule(
            Effect::Deny,
            action_kind,
            format!("{ws}/{name}"),
            "Never touch these .env files at the workspace root",
        )
    })
}

// shortcut: only the listed .env files at the workspace root are denied, so other and nested secrets (.env.*, **/.env, *.pem, *.key, id_rsa*, id_ed25519*) stay readable. Deny rules accept such globs, upgrade once the product decision to generate them is made.
fn read_only_rules(ws: &str) -> Vec<PolicyRuleInput> {
    let mut rules = vec![rule(
        Effect::Allow,
        ActionKind::FileRead,
        format!("{ws}/**"),
        "Read files in the workspace",
    )];
    rules.extend(deny_root_secrets(ws, ActionKind::FileRead));
    rules
}

fn edit_workspace_rules(ws: &str) -> Vec<PolicyRuleInput> {
    let mut rules = read_only_rules(ws);
    rules.extend([
        rule(
            Effect::Allow,
            ActionKind::FileWrite,
            format!("{ws}/**"),
            "Create and edit files in the workspace",
        ),
        rule(
            Effect::Allow,
            ActionKind::FileDelete,
            format!("{ws}/**"),
            "Delete files in the workspace",
        ),
        rule(
            Effect::Deny,
            ActionKind::FileWrite,
            format!("{ws}/.git/**"),
            "Never write git metadata",
        ),
        rule(
            Effect::Deny,
            ActionKind::FileDelete,
            format!("{ws}/.git/**"),
            "Never delete git metadata",
        ),
    ]);
    rules.extend(deny_root_secrets(ws, ActionKind::FileWrite));
    rules.extend(deny_root_secrets(ws, ActionKind::FileDelete));
    rules
}

fn run_tests_rules(ws: &str) -> Vec<PolicyRuleInput> {
    let mut rules = edit_workspace_rules(ws);
    rules.extend([
        rule(Effect::Allow, ActionKind::ShellExec, "cargo", "Run cargo"),
        rule(
            Effect::RequireApproval,
            ActionKind::ShellExec,
            "npm",
            "Run npm after approval",
        ),
        rule(
            Effect::RequireApproval,
            ActionKind::ShellExec,
            "pnpm",
            "Run pnpm after approval",
        ),
        rule(
            Effect::RequireApproval,
            ActionKind::ShellExec,
            "git",
            "Run git after approval",
        ),
    ]);
    rules
}

fn web_research_rules(ws: &str) -> Vec<PolicyRuleInput> {
    let mut rules = read_only_rules(ws);
    rules.extend([
        rule(
            Effect::Allow,
            ActionKind::NetworkConnect,
            "docs.rs:443",
            "Fetch documentation from docs.rs",
        ),
        rule(
            Effect::Allow,
            ActionKind::NetworkConnect,
            "en.wikipedia.org:443",
            "Fetch articles from Wikipedia",
        ),
    ]);
    rules
}

/// Builds a `proposed` contract from the template that matches `req.intent`.
///
/// `ids` receives `ctr_` once, then `rul_` once per rule, in order. `now` sets both timestamps.
/// `workspace_root` must be an absolute path with no wildcards, and is checked before use.
pub fn propose_from_template(
    req: &GenerateProposedContractRequest,
    workspace_root: &str,
    ids: &mut dyn FnMut(&str) -> String,
    now: &str,
) -> Result<SecurityContract, ErrorEnvelope> {
    // The root alone catches '' and '/', which would otherwise make '/**' cover the whole disk.
    // The composed pattern catches a root that ends in '/**'.
    validate_resource(ActionKind::FileRead, workspace_root)
        .and_then(|()| validate_resource(ActionKind::FileRead, &format!("{workspace_root}/**")))
        .map_err(|reason| {
            error(
                ErrorCode::InvalidArgument,
                &format!("workspace root {reason}"),
            )
        })?;

    let template = select(&req.intent);
    let check = ValidateContractRequest {
        agent_id: req.agent_id.clone(),
        name: template.name.to_owned(),
        rules: (template.rules)(workspace_root),
    };
    let response = validate_contract(&check);
    if !response.valid {
        // Only the agent id comes from the request. Any other failure is a bug in a template.
        return Err(if response.errors.iter().any(|e| e.path == "agentId") {
            error(ErrorCode::InvalidArgument, "agent id is not valid")
        } else {
            error(ErrorCode::Internal, "generated proposal failed validation")
        });
    }

    let ValidateContractRequest {
        agent_id,
        name,
        rules,
    } = check;
    let contract_id = ids("ctr_");
    let rules = rules
        .into_iter()
        .map(|input| PolicyRule {
            id: ids("rul_"),
            contract_id: contract_id.clone(),
            effect: input.effect,
            action_kind: input.action_kind,
            resource: input.resource,
            description: input.description,
            enabled: input.enabled,
        })
        .collect();
    Ok(SecurityContract {
        id: contract_id,
        agent_id,
        name,
        status: ContractStatus::Proposed,
        default_effect: DefaultEffect::Deny,
        // The intent is not stored. The proposal is generated from the template, and the user's text is never echoed.
        intent: None,
        proposal_source: Some(ProposalSource::Template),
        rules,
        approved_at: None,
        provenance: Provenance::Real,
        created_at: now.to_owned(),
        updated_at: now.to_owned(),
    })
}

/// First template in `TEMPLATES` whose keyword is a whole word of the intent, else the read-only fallback.
fn select(intent: &str) -> &'static Template {
    let words: Vec<String> = intent
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .collect();
    TEMPLATES
        .iter()
        .find(|t| t.keywords.iter().any(|k| words.iter().any(|w| w == k)))
        .unwrap_or(&READ_ONLY)
}

fn error(code: ErrorCode, message: &str) -> ErrorEnvelope {
    ErrorEnvelope {
        code,
        message: message.to_owned(),
        details: None,
    }
}
