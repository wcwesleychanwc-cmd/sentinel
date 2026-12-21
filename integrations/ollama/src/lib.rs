//! Local Ollama client for contract proposals (P6-D1-03).
//!
//! Advisory only. Functions here return status values or `proposed` contracts. They never decide
//! anything, and the crate does not depend on `sentinel-policy` or `sentinel-ipc`. Endpoints are
//! loopback only. Error messages are fixed text, and model output is never echoed or logged.

mod http;

use std::time::Duration;

use sentinel_contracts::{validate_contract, validate_resource};
use sentinel_types::{
    ActionKind, ContractStatus, DefaultEffect, Effect, ErrorCode, ErrorEnvelope,
    GenerateProposedContractRequest, LocalModelProvider, LocalModelState, LocalModelStatus,
    ModelAuthority, PolicyRule, PolicyRuleInput, ProposalSource, Provenance, SecurityContract,
    ValidateContractRequest, ValidationError,
};
use serde::Deserialize;
use serde_json::json;

use http::{Endpoint, HttpError};

pub const DEFAULT_ENDPOINT: &str = "http://127.0.0.1:11434";

const READ_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_NAME_CHARS: usize = 120;
const MAX_RULES: usize = 50;
const MAX_DESCRIPTION_CHARS: usize = 200;

const SYSTEM_PROMPT: &str = "You propose a security contract for an AI coding agent. Reply with one JSON object and nothing else: {\"name\": string of at most 120 characters, \"rules\": array of at most 50 rules}. Each rule is {\"effect\": \"allow\" | \"deny\" | \"require_approval\", \"actionKind\": \"file_read\" | \"file_write\" | \"file_delete\" | \"shell_exec\" | \"network_connect\" | \"mcp_call\" | \"secret_access\", \"resource\": string, \"description\": string of at most 200 characters}. File resources are absolute paths inside the workspace root given in the request and may end in /** for a folder. network_connect is host:port, shell_exec is a program name, mcp_call is server/tool and secret_access is a secret name. Access is denied by default, so allow only what the intent needs. Add no other keys.";

/// Reports the local model state with `GET /api/tags`. Never fails: every problem becomes a state.
/// An endpoint that breaks the loopback policy is reported as `error` without any network call.
/// `ready` means the server answered and the model (or any model, when none is named) is installed.
pub fn status(endpoint: &str, model_name: Option<&str>, now: &str) -> LocalModelStatus {
    let state = match Endpoint::parse(endpoint) {
        None => LocalModelState::Error,
        Some(ep) => match http::request(&ep, "GET", "/api/tags", b"", READ_TIMEOUT) {
            Err(HttpError::Unreachable) => LocalModelState::Unreachable,
            Err(_) => LocalModelState::Error,
            Ok(body) => match serde_json::from_slice::<Tags>(&body) {
                Err(_) => LocalModelState::Error,
                Ok(tags) => {
                    let installed = model_name.is_none_or(|wanted| {
                        tags.models
                            .iter()
                            .any(|listed| same_model(&listed.name, wanted))
                    });
                    if installed {
                        LocalModelState::Ready
                    } else {
                        // Server reachable, model not pulled.
                        LocalModelState::NotInstalled
                    }
                }
            },
        },
    };
    status_with(state, endpoint, model_name, now)
}

/// The status to report when the user has turned the local model off. No network call is made.
pub fn disabled_status(endpoint: &str, model_name: Option<&str>, now: &str) -> LocalModelStatus {
    status_with(LocalModelState::Disabled, endpoint, model_name, now)
}

fn status_with(
    state: LocalModelState,
    endpoint: &str,
    model_name: Option<&str>,
    now: &str,
) -> LocalModelStatus {
    LocalModelStatus {
        provider: LocalModelProvider::Ollama,
        state,
        endpoint: endpoint.to_owned(),
        model_name: model_name.map(str::to_owned),
        authority: ModelAuthority::Advisory,
        last_checked_at: now.to_owned(),
        provenance: Provenance::Real,
    }
}

/// Asks the local model for a proposal (`POST /api/generate`, `stream: false`, `format: json`) and
/// returns it as a `proposed` contract. Only the intent and the workspace root are sent.
///
/// `ids` receives `ctr_` once, then `rul_` once per rule, as in `propose_from_template`.
/// Errors: `invalid_argument` for a bad endpoint, workspace root or agent id; `local_model_unavailable`
/// when the model cannot be reached or answers with an error; `contract_invalid` when the output is
/// not the expected shape, exceeds a size limit or fails `validate_contract`.
pub fn propose(
    endpoint: &str,
    model: &str,
    req: &GenerateProposedContractRequest,
    workspace_root: &str,
    ids: &mut dyn FnMut(&str) -> String,
    now: &str,
) -> Result<SecurityContract, ErrorEnvelope> {
    let ep = Endpoint::parse(endpoint).ok_or_else(|| {
        error(
            ErrorCode::InvalidArgument,
            "endpoint must be a loopback http URL",
        )
    })?;
    check_workspace_root(workspace_root)?;

    let prompt = format!("Workspace root: {workspace_root}\nIntent: {}", req.intent);
    let body = json!({
        "model": model,
        "system": SYSTEM_PROMPT,
        "prompt": prompt,
        "stream": false,
        "format": "json",
    });
    let body =
        serde_json::to_vec(&body).map_err(|_| error(ErrorCode::Internal, "request failed"))?;
    let raw =
        http::request(&ep, "POST", "/api/generate", &body, READ_TIMEOUT).map_err(|e| match e {
            HttpError::TooLarge => error(
                ErrorCode::ContractInvalid,
                "local model response is too large",
            ),
            HttpError::Unreachable | HttpError::Malformed => unavailable(),
        })?;
    let generated: Generated = serde_json::from_slice(&raw).map_err(|_| unavailable())?;
    let proposal: ModelProposal = serde_json::from_str(&generated.response).map_err(|_| {
        error(
            ErrorCode::ContractInvalid,
            "model output does not match the proposal schema",
        )
    })?;
    if proposal.name.chars().count() > MAX_NAME_CHARS
        || proposal.rules.len() > MAX_RULES
        || proposal.rules.iter().any(|rule| {
            rule.description
                .as_deref()
                .is_some_and(|d| d.chars().count() > MAX_DESCRIPTION_CHARS)
        })
    {
        return Err(error(
            ErrorCode::ContractInvalid,
            "model output exceeds the proposal size limits",
        ));
    }

    let check = ValidateContractRequest {
        agent_id: req.agent_id.clone(),
        name: proposal.name,
        rules: proposal
            .rules
            .into_iter()
            .map(|rule| PolicyRuleInput {
                effect: rule.effect,
                action_kind: rule.action_kind,
                resource: rule.resource,
                description: rule.description,
                enabled: true,
            })
            .collect(),
    };
    let response = validate_contract(&check);
    if !response.valid {
        // The agent id comes from the request, so it is an argument error, as in templates.
        return Err(if response.errors.iter().any(|e| e.path == "agentId") {
            error(ErrorCode::InvalidArgument, "agent id is not valid")
        } else {
            contract_invalid(response.errors)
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
        // The intent is not stored, as in templates.
        intent: None,
        proposal_source: Some(ProposalSource::LocalModel),
        rules,
        approved_at: None,
        provenance: Provenance::Real,
        created_at: now.to_owned(),
        updated_at: now.to_owned(),
    })
}

/// Same rule as `propose_from_template`: the root alone catches '' and '/', and the composed
/// pattern catches a root that ends in '/**'.
fn check_workspace_root(root: &str) -> Result<(), ErrorEnvelope> {
    validate_resource(ActionKind::FileRead, root)
        .and_then(|()| validate_resource(ActionKind::FileRead, &format!("{root}/**")))
        .map_err(|reason| {
            error(
                ErrorCode::InvalidArgument,
                &format!("workspace root {reason}"),
            )
        })
}

/// Compares names the way Ollama does: a name without a tag means `:latest`.
fn same_model(listed: &str, wanted: &str) -> bool {
    with_tag(listed) == with_tag(wanted)
}

fn with_tag(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("{name}:latest")
    }
}

/// Response of `GET /api/tags`. Other fields are ignored.
#[derive(Deserialize)]
struct Tags {
    models: Vec<Tag>,
}

#[derive(Deserialize)]
struct Tag {
    name: String,
}

/// Response of `POST /api/generate` with `stream: false`. Other fields are ignored.
#[derive(Deserialize)]
struct Generated {
    response: String,
}

/// The only shape accepted from the model. Unknown fields are rejected, so a model cannot set
/// `status`, `defaultEffect`, ids, provenance or `proposalSource`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModelProposal {
    name: String,
    rules: Vec<ModelRule>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ModelRule {
    effect: Effect,
    action_kind: ActionKind,
    resource: String,
    description: Option<String>,
}

fn unavailable() -> ErrorEnvelope {
    error(
        ErrorCode::LocalModelUnavailable,
        "local model is unavailable or returned an error",
    )
}

/// The `contract_invalid` error for a non-empty error list, with the same details shape as the contracts crate.
fn contract_invalid(errors: Vec<ValidationError>) -> ErrorEnvelope {
    let details = serde_json::to_value(&errors)
        .ok()
        .map(|list| serde_json::Map::from_iter([("errors".to_owned(), list)]));
    ErrorEnvelope {
        code: ErrorCode::ContractInvalid,
        message: "contract failed validation".to_owned(),
        details,
    }
}

fn error(code: ErrorCode, message: &str) -> ErrorEnvelope {
    ErrorEnvelope {
        code,
        message: message.to_owned(),
        details: None,
    }
}
