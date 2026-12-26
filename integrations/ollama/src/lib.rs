//! Local model client for contract proposals (P6-D1-03).
//!
//! Two dialects over loopback HTTP: Ollama, and OpenAI-compatible servers such as LM Studio.
//! Advisory only. Functions here return status values or `proposed` contracts. They never decide
//! anything, and the crate does not depend on `sentinel-policy` or `sentinel-ipc`. Endpoints are
//! loopback only. Error messages are fixed text, and model output is never echoed or logged.

mod http;

use std::time::Duration;

use sentinel_contracts::{MAX_INTENT_CHARS, validate_contract, validate_resource};
use sentinel_types::{
    ActionKind, ContractStatus, DefaultEffect, Effect, ErrorCode, ErrorEnvelope,
    GenerateProposedContractRequest, LocalModelProvider, LocalModelState, LocalModelStatus,
    ModelAuthority, PolicyRule, PolicyRuleInput, ProposalSource, Provenance, SecurityContract,
    ValidateContractRequest, ValidationError,
};
use serde::Deserialize;
use serde_json::{Value, json};

use http::{Endpoint, HttpError};

pub const DEFAULT_ENDPOINT: &str = "http://127.0.0.1:11434";

/// Fixed instruction for any model server. Pair it with `user_message`.
pub const SYSTEM_PROMPT: &str = "You propose a security contract for an AI coding agent. Reply with one JSON object and nothing else: {\"name\": string of at most 120 characters, \"rules\": array of at most 50 rules}. Each rule is {\"effect\": \"allow\" | \"deny\" | \"require_approval\", \"actionKind\": \"file_read\" | \"file_write\" | \"file_delete\" | \"shell_exec\" | \"network_connect\" | \"mcp_call\" | \"secret_access\", \"resource\": string, \"description\": string of at most 200 characters}. File resources are absolute paths inside the workspace root given in the request and may end in /** for a folder. network_connect is host:port, shell_exec is a program name, mcp_call is server/tool and secret_access is a secret name. Access is denied by default, so allow only what the intent needs. To forbid all network, MCP or secret access, write no rule for it: a bare * or a phrase is not a valid resource there. Add no other keys.";

const READ_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_NAME_CHARS: usize = 120;
const MAX_RULES: usize = 50;
const MAX_DESCRIPTION_CHARS: usize = 200;

/// Which local API a server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Ollama: `GET /api/tags`, `POST /api/generate`.
    Ollama,
    /// OpenAI-compatible servers such as LM Studio: `GET /v1/models`, `POST /v1/chat/completions`.
    OpenAiCompatible,
}

impl Dialect {
    fn provider(self) -> LocalModelProvider {
        match self {
            Self::Ollama => LocalModelProvider::Ollama,
            Self::OpenAiCompatible => LocalModelProvider::OpenAiCompatible,
        }
    }
}

/// A local model server: its dialect, its loopback endpoint (scheme, host and port only) and how
/// long one response may take. A first LM Studio call loads the model, so it may need more time.
#[derive(Debug, Clone)]
pub struct Server {
    pub dialect: Dialect,
    pub endpoint: String,
    pub read_timeout: Duration,
}

impl Server {
    pub fn new(dialect: Dialect, endpoint: &str) -> Self {
        Self {
            dialect,
            endpoint: endpoint.to_owned(),
            read_timeout: READ_TIMEOUT,
        }
    }

    /// The model to use when none is named: the first listed one that is not an embedding model.
    // shortcut: embedding models are recognised by name, upgrade if the server APIs report a model type.
    pub fn default_model(&self) -> Option<String> {
        let ep = Endpoint::parse(&self.endpoint)?;
        let listed = self.list_models(&ep).ok()?;
        listed.into_iter().find(|name| !name.contains("embed"))
    }

    /// Reports the local model state. Never fails: every problem becomes a state.
    /// An endpoint that breaks the loopback policy is reported as `error` without any network call.
    /// `ready` means the server answered and the model (or any model, when none is named) is installed.
    pub fn status(&self, model_name: Option<&str>, now: &str) -> LocalModelStatus {
        let state = match Endpoint::parse(&self.endpoint) {
            None => LocalModelState::Error,
            Some(ep) => match self.list_models(&ep) {
                Err(HttpError::Unreachable) => LocalModelState::Unreachable,
                Err(_) => LocalModelState::Error,
                Ok(listed) => {
                    let installed = model_name.is_none_or(|wanted| {
                        listed.iter().any(|name| self.same_model(name, wanted))
                    });
                    if installed {
                        LocalModelState::Ready
                    } else {
                        // Server reachable, model not installed.
                        LocalModelState::NotInstalled
                    }
                }
            },
        };
        status_with(
            self.dialect.provider(),
            state,
            &self.endpoint,
            model_name,
            now,
        )
    }

    /// The status to report when the user has turned the local model off. No network call is made.
    pub fn disabled_status(&self, model_name: Option<&str>, now: &str) -> LocalModelStatus {
        status_with(
            self.dialect.provider(),
            LocalModelState::Disabled,
            &self.endpoint,
            model_name,
            now,
        )
    }

    /// Asks the model for a proposal and returns it as a `proposed` contract. Only the intent and
    /// the workspace root are sent.
    ///
    /// `ids` receives `ctr_` once, then `rul_` once per rule, as in `propose_from_template`.
    /// Errors: `invalid_argument` for a bad endpoint, workspace root, agent id or oversized intent;
    /// `local_model_unavailable` when the model cannot be reached or answers without the expected
    /// fields; the rest as for `parse_proposal`.
    pub fn propose(
        &self,
        model: &str,
        req: &GenerateProposedContractRequest,
        workspace_root: &str,
        ids: &mut dyn FnMut(&str) -> String,
        now: &str,
    ) -> Result<SecurityContract, ErrorEnvelope> {
        let ep = Endpoint::parse(&self.endpoint).ok_or_else(endpoint_error)?;
        check_request(req, workspace_root)?;
        let text = match self.dialect {
            Dialect::Ollama => self.generate(&ep, model, req, workspace_root)?,
            Dialect::OpenAiCompatible => self.chat(&ep, model, req, workspace_root)?,
        };
        parse_proposal(&text, req, workspace_root, ids, now)
    }

    /// Model names the server lists.
    fn list_models(&self, ep: &Endpoint) -> Result<Vec<String>, HttpError> {
        match self.dialect {
            Dialect::Ollama => {
                let body = http::request(ep, "GET", "/api/tags", b"", self.read_timeout)?;
                let tags: Tags = serde_json::from_slice(&body).map_err(|_| HttpError::Malformed)?;
                Ok(tags.models.into_iter().map(|m| m.name).collect())
            }
            Dialect::OpenAiCompatible => {
                let body = http::request(ep, "GET", "/v1/models", b"", self.read_timeout)?;
                let list: ModelList =
                    serde_json::from_slice(&body).map_err(|_| HttpError::Malformed)?;
                Ok(list.data.into_iter().map(|m| m.id).collect())
            }
        }
    }

    /// Ollama names may omit the tag (`:latest`). OpenAI-compatible ids are matched exactly.
    fn same_model(&self, listed: &str, wanted: &str) -> bool {
        match self.dialect {
            Dialect::Ollama => with_tag(listed) == with_tag(wanted),
            Dialect::OpenAiCompatible => listed == wanted,
        }
    }

    /// `POST /api/generate` with `format: json`. The model text is the `response` field.
    fn generate(
        &self,
        ep: &Endpoint,
        model: &str,
        req: &GenerateProposedContractRequest,
        workspace_root: &str,
    ) -> Result<String, ErrorEnvelope> {
        let body = json!({
            "model": model,
            "system": SYSTEM_PROMPT,
            "prompt": user_message(workspace_root, &req.intent),
            "stream": false,
            "format": "json",
        });
        let raw = self.post(ep, "/api/generate", &body)?;
        let generated: Generated = serde_json::from_slice(&raw).map_err(|_| unavailable())?;
        Ok(generated.response)
    }

    /// `POST /v1/chat/completions` with a `json_schema` response format. The model text is
    /// `choices[0].message.content`, without a leading `<think>` block.
    fn chat(
        &self,
        ep: &Endpoint,
        model: &str,
        req: &GenerateProposedContractRequest,
        workspace_root: &str,
    ) -> Result<String, ErrorEnvelope> {
        let body = json!({
            "model": model,
            "messages": [
                {"role": "system", "content": SYSTEM_PROMPT},
                {"role": "user", "content": user_message(workspace_root, &req.intent)},
            ],
            "temperature": 0,
            "stream": false,
            "response_format": {
                "type": "json_schema",
                "json_schema": {"name": "contract_proposal", "schema": proposal_schema()},
            },
        });
        let raw = self.post(ep, "/v1/chat/completions", &body)?;
        let reply: ChatReply = serde_json::from_slice(&raw).map_err(|_| unavailable())?;
        let content = reply
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.message.content)
            .ok_or_else(unavailable)?;
        Ok(strip_think(&content).to_owned())
    }

    fn post(&self, ep: &Endpoint, path: &str, body: &Value) -> Result<Vec<u8>, ErrorEnvelope> {
        let bytes =
            serde_json::to_vec(body).map_err(|_| error(ErrorCode::Internal, "request failed"))?;
        http::request(ep, "POST", path, &bytes, self.read_timeout).map_err(|e| match e {
            HttpError::TooLarge => error(
                ErrorCode::ContractInvalid,
                "local model response is too large",
            ),
            HttpError::Unreachable | HttpError::Malformed => unavailable(),
        })
    }
}

/// True when `endpoint` passes the loopback policy every request here enforces. No network call.
pub fn is_loopback_endpoint(endpoint: &str) -> bool {
    Endpoint::parse(endpoint).is_some()
}

/// Reports the Ollama model state with `GET /api/tags`. See `Server::status`.
pub fn status(endpoint: &str, model_name: Option<&str>, now: &str) -> LocalModelStatus {
    Server::new(Dialect::Ollama, endpoint).status(model_name, now)
}

/// The Ollama `disabled` status. See `Server::disabled_status`.
pub fn disabled_status(endpoint: &str, model_name: Option<&str>, now: &str) -> LocalModelStatus {
    Server::new(Dialect::Ollama, endpoint).disabled_status(model_name, now)
}

/// Asks Ollama for a proposal with `POST /api/generate`. See `Server::propose`.
pub fn propose(
    endpoint: &str,
    model: &str,
    req: &GenerateProposedContractRequest,
    workspace_root: &str,
    ids: &mut dyn FnMut(&str) -> String,
    now: &str,
) -> Result<SecurityContract, ErrorEnvelope> {
    Server::new(Dialect::Ollama, endpoint).propose(model, req, workspace_root, ids, now)
}

fn status_with(
    provider: LocalModelProvider,
    state: LocalModelState,
    endpoint: &str,
    model_name: Option<&str>,
    now: &str,
) -> LocalModelStatus {
    LocalModelStatus {
        provider,
        state,
        endpoint: endpoint.to_owned(),
        model_name: model_name.map(str::to_owned),
        authority: ModelAuthority::Advisory,
        last_checked_at: now.to_owned(),
        provenance: Provenance::Real,
    }
}

/// The user message sent with `SYSTEM_PROMPT`. It holds only the workspace root and the intent.
pub fn user_message(workspace_root: &str, intent: &str) -> String {
    format!("Workspace root: {workspace_root}\nIntent: {intent}")
}

/// Turns the model's text into a `proposed` contract. This is everything after the HTTP call, and
/// it is public so other model servers can reuse it.
///
/// The text must be one JSON object with only `name` and `rules`. Every file rule must name the
/// workspace root or a path below it, and every rule must pass `validate_contract`. One bad rule
/// rejects the whole proposal. Errors: `invalid_argument` for a bad workspace root or agent id;
/// `contract_invalid` for anything else, with `details.errors` paths where available. The model text
/// is never echoed.
pub fn parse_proposal(
    model_text: &str,
    req: &GenerateProposedContractRequest,
    workspace_root: &str,
    ids: &mut dyn FnMut(&str) -> String,
    now: &str,
) -> Result<SecurityContract, ErrorEnvelope> {
    check_workspace_root(workspace_root)?;
    let proposal: ModelProposal = serde_json::from_str(model_text).map_err(|_| {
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

    let mut errors: Vec<ValidationError> = proposal
        .rules
        .iter()
        .enumerate()
        .filter(|(_, rule)| {
            is_file_kind(rule.action_kind) && !inside_root(&rule.resource, workspace_root)
        })
        .map(|(i, _)| ValidationError {
            path: format!("rules[{i}].resource"),
            code: ErrorCode::ContractInvalid,
            message: "file rules must name the workspace root or a path under it".to_owned(),
        })
        .collect();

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
    if response.errors.iter().any(|e| e.path == "agentId") {
        // The agent id comes from the request, so it is an argument error, as in templates.
        return Err(error(ErrorCode::InvalidArgument, "agent id is not valid"));
    }
    errors.extend(response.errors);
    if !errors.is_empty() {
        return Err(contract_invalid(errors));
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

/// Checks made before anything is sent: the workspace root and the intent length.
pub fn check_request(
    req: &GenerateProposedContractRequest,
    workspace_root: &str,
) -> Result<(), ErrorEnvelope> {
    check_workspace_root(workspace_root)?;
    if req.intent.chars().count() > MAX_INTENT_CHARS {
        return Err(error(
            ErrorCode::InvalidArgument,
            &format!("intent must be at most {MAX_INTENT_CHARS} characters"),
        ));
    }
    Ok(())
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

/// The path-based kinds. Other kinds take names (programs, hosts, servers, secrets) and are left to
/// validation and human review.
fn is_file_kind(kind: ActionKind) -> bool {
    matches!(
        kind,
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
    )
}

/// True when `resource` is `root` itself or a path below it. Compared on whole `/` segments, so
/// `<root>x/**` is outside. A `.` or `..` segment is outside too.
fn inside_root(resource: &str, root: &str) -> bool {
    let Some(rest) = resource.strip_prefix(root) else {
        return false;
    };
    rest.is_empty()
        || rest.strip_prefix('/').is_some_and(|tail| {
            !tail
                .split('/')
                .any(|segment| segment == "." || segment == "..")
        })
}

/// JSON schema of the proposal shape, sent as the OpenAI-compatible `json_schema` response format.
/// The parser is still strict, so this only steers the model.
pub fn proposal_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "rules": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "effect": {"type": "string", "enum": ["allow", "deny", "require_approval"]},
                        "actionKind": {"type": "string", "enum": [
                            "file_read", "file_write", "file_delete", "shell_exec",
                            "network_connect", "mcp_call", "secret_access",
                        ]},
                        "resource": {"type": "string"},
                        "description": {"type": "string"},
                    },
                    "required": ["effect", "actionKind", "resource"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["name", "rules"],
        "additionalProperties": false,
    })
}

/// `proposal_schema` in the strict form some providers need: every property is required, and an
/// optional one may be null.
pub fn strict_schema() -> Value {
    let mut schema = proposal_schema();
    let rule = &mut schema["properties"]["rules"]["items"];
    rule["properties"]["description"] = json!({"type": ["string", "null"]});
    rule["required"] = json!(["effect", "actionKind", "resource", "description"]);
    schema
}

/// Drops a leading `<think>...</think>` block that some reasoning models emit. Anything else,
/// including an unclosed block, is returned unchanged and then fails the parser.
fn strip_think(content: &str) -> &str {
    content
        .trim_start()
        .strip_prefix("<think>")
        .and_then(|rest| rest.split_once("</think>"))
        .map_or(content, |(_, after)| after)
}

/// Compares Ollama names the way Ollama does: a name without a tag means `:latest`.
fn with_tag(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("{name}:latest")
    }
}

/// Response of Ollama `GET /api/tags`. Other fields are ignored.
#[derive(Deserialize)]
struct Tags {
    models: Vec<Tag>,
}

#[derive(Deserialize)]
struct Tag {
    name: String,
}

/// Response of OpenAI-compatible `GET /v1/models`. Other fields are ignored.
#[derive(Deserialize)]
struct ModelList {
    data: Vec<ModelId>,
}

#[derive(Deserialize)]
struct ModelId {
    id: String,
}

/// Response of Ollama `POST /api/generate` with `stream: false`. Other fields are ignored.
#[derive(Deserialize)]
struct Generated {
    response: String,
}

/// Response of OpenAI-compatible `POST /v1/chat/completions`. Other fields are ignored.
#[derive(Deserialize)]
struct ChatReply {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: ChatMessage,
}

#[derive(Deserialize)]
struct ChatMessage {
    content: Option<String>,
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

fn endpoint_error() -> ErrorEnvelope {
    error(
        ErrorCode::InvalidArgument,
        "endpoint must be a loopback http URL",
    )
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
