//! Agents, contract creation, proposals, the permission diff and the model settings. A proposal is
//! advisory and changes nothing: only `create_contract` with `userConfirmed` changes what the hook is judged by.

use std::collections::VecDeque;
use std::sync::{Mutex, TryLockError};

use sentinel_audit::events::{contract_activated_event, new_id, session_started_event};
use sentinel_cloud_models::{CloudModels, KeyStore};
use sentinel_contracts::{MAX_INTENT_CHARS, check_create_contract, propose_from_template};
use sentinel_ipc::simulated_session;
use sentinel_ipc::utc_now;
use sentinel_ollama::{Dialect, Server, is_loopback_endpoint};
use sentinel_types::{
    Agent, AiAccountProvider, AiAccountStatus, CalculatePermissionDiffRequest,
    ClearCloudKeyRequest, CloudModelStatus, ConfigureCloudModelRequest, ConfigureLocalModelRequest,
    ContractStatus, CreateContractRequest, DefaultEffect, ErrorCode, ErrorEnvelope,
    GenerateProposedContractRequest, LocalModelState, LocalModelStatus, PermissionGraph,
    PolicyRule, ProposalSource, Provenance, SecurityContract, ValidateContractRequest,
    ValidateContractResponse,
};
use serde_json::Value;

use crate::sessions::placeholder;
use crate::state::{attributed, internal, parse};
use crate::{AppState, envelope};

const DEFAULT_LOCAL_ENDPOINT: &str = "http://127.0.0.1:1234";
const MAX_MODEL_NAME_CHARS: usize = 200;
/// Proposals remembered so the diff can find them. The oldest is dropped.
const PROPOSAL_LIMIT: usize = 20;

/// In memory only: proposals and model settings are lost on exit. Cloud keys are in the keychain.
#[derive(Default)]
pub(crate) struct Ai {
    proposals: Mutex<VecDeque<SecurityContract>>,
    local_model: Mutex<LocalModel>,
    cloud: CloudModels,
    /// Held while a proposal is generated. Only ever `try_lock`ed, so nothing waits on it.
    generating: Mutex<()>,
}

/// Disabled by default. Always the OpenAI-compatible API, which LM Studio and Ollama (`/v1`) both serve.
#[derive(Clone)]
struct LocalModel {
    enabled: bool,
    endpoint: String,
    model_name: Option<String>,
    /// The result of the last check of these settings, for `get_app_status`.
    last: Option<LocalModelStatus>,
}

impl Default for LocalModel {
    fn default() -> Self {
        Self {
            enabled: false,
            endpoint: DEFAULT_LOCAL_ENDPOINT.to_owned(),
            model_name: None,
            last: None,
        }
    }
}

impl LocalModel {
    fn server(&self) -> Server {
        Server::new(Dialect::OpenAiCompatible, &self.endpoint)
    }

    /// A disabled model makes no network call.
    fn status(&self) -> LocalModelStatus {
        let (server, name) = (self.server(), self.model_name.as_deref());
        if self.enabled {
            server.status(name, &utc_now())
        } else {
            server.disabled_status(name, &utc_now())
        }
    }

    /// The server and model to ask, only when enabled, ready and there is a model.
    fn ready(&self) -> Option<(Server, String)> {
        if !self.enabled || self.status().state != LocalModelState::Ready {
            return None;
        }
        let server = self.server();
        let model = self.model_name.clone().or_else(|| server.default_model())?;
        Some((server, model))
    }
}

impl AppState {
    fn local_model(&self) -> Result<LocalModel, ErrorEnvelope> {
        // A copy, so no lock is held during network calls.
        self.ai
            .local_model
            .lock()
            .map(|m| m.clone())
            .map_err(|_| internal())
    }

    /// Asks the server, and remembers the answer unless the settings changed meanwhile.
    fn check_local_model(&self, asked: LocalModel) -> Result<LocalModelStatus, ErrorEnvelope> {
        let status = asked.status();
        let mut current = self.ai.local_model.lock().map_err(|_| internal())?;
        if (current.enabled, &current.endpoint, &current.model_name)
            == (asked.enabled, &asked.endpoint, &asked.model_name)
        {
            current.last = Some(status.clone());
        }
        Ok(status)
    }

    /// The configured model with its last checked state. No network call. An enabled model that was
    /// never checked is `unreachable`: the schema has no `unknown` and it must not read as ready.
    pub(crate) fn known_local_model_status(&self, now: &str) -> LocalModelStatus {
        let model = self
            .ai
            .local_model
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(last) = model.last.clone().filter(|_| model.enabled) {
            return last;
        }
        let mut status = model
            .server()
            .disabled_status(model.model_name.as_deref(), now);
        if model.enabled {
            status.state = LocalModelState::Unreachable;
        }
        status
    }

    fn known_agent(&self, agent_id: &str) -> Result<(), ErrorEnvelope> {
        match &*self.agent.read().map_err(|_| internal())? {
            Some(agent) if agent.id == agent_id => Ok(()),
            _ => Err(envelope(ErrorCode::NotFound, "Agent not found.")),
        }
    }

    pub fn list_agents(&self) -> Result<Vec<Agent>, ErrorEnvelope> {
        self.authorizer()?;
        let agent = self.agent.read().map_err(|_| internal())?;
        Ok(agent.iter().cloned().collect())
    }

    pub fn validate_contract(
        &self,
        request: Value,
    ) -> Result<ValidateContractResponse, ErrorEnvelope> {
        let req: ValidateContractRequest = parse(request)?;
        Ok(sentinel_contracts::validate_contract(&req))
    }

    /// Returns a `proposed` contract for the agent. May block on the local model for a while.
    pub fn generate_proposed_contract(
        &self,
        request: Value,
    ) -> Result<SecurityContract, ErrorEnvelope> {
        let req: GenerateProposedContractRequest = parse(request)?;
        let authorizer = {
            let _changes = self.changes.lock().map_err(|_| internal())?;
            let current = self.authorizer()?;
            self.known_agent(&req.agent_id)?;
            current
        };
        if req.cloud_provider.is_some() != (req.engine == Some(ProposalSource::CloudModel)) {
            return Err(envelope(
                ErrorCode::InvalidArgument,
                "cloudProvider goes with the cloud_model engine, and only with it.",
            ));
        }
        if req.intent.chars().count() > MAX_INTENT_CHARS {
            return Err(envelope(ErrorCode::InvalidArgument, "Intent is too long."));
        }
        let _one = match self.ai.generating.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return Err(envelope(
                    ErrorCode::Conflict,
                    "A proposal is already being generated.",
                ));
            }
        };
        let root = authorizer.workspace_root().ok_or_else(internal)?;
        let local = self.local_model()?;
        // Only an omitted or local_model engine touches the local model.
        let ready = match req.engine {
            None | Some(ProposalSource::LocalModel) => local.ready(),
            _ => None,
        };
        let engine = req.engine.unwrap_or(if ready.is_some() {
            ProposalSource::LocalModel
        } else {
            ProposalSource::Template
        });
        let now = utc_now();
        let mut ids = new_id;
        let proposal = match engine {
            ProposalSource::Template => propose_from_template(&req, root, &mut ids, &now),
            ProposalSource::LocalModel => match ready {
                Some((server, model)) => server.propose(&model, &req, root, &mut ids, &now),
                None => Err(envelope(
                    ErrorCode::LocalModelUnavailable,
                    "The local model is not ready.",
                )),
            },
            // Never the default and never a fallback. Without consent this returns before starting a tool.
            ProposalSource::ClaudeCode => sentinel_ai_accounts::propose(
                AiAccountProvider::ClaudeCode,
                &req,
                root,
                &mut ids,
                &now,
            ),
            ProposalSource::Codex => {
                sentinel_ai_accounts::propose(AiAccountProvider::Codex, &req, root, &mut ids, &now)
            }
            ProposalSource::Antigravity => sentinel_ai_accounts::propose(
                AiAccountProvider::Antigravity,
                &req,
                root,
                &mut ids,
                &now,
            ),
            // Never the default and never a fallback. Without consent nothing is read or sent.
            ProposalSource::CloudModel => self.ai.cloud.propose(&req, root, &mut ids, &now),
        }?;
        let _changes = self.changes.lock().map_err(|_| internal())?;
        self.known_agent(&req.agent_id)?;
        let mut proposals = self.ai.proposals.lock().map_err(|_| internal())?;
        if proposals.len() >= PROPOSAL_LIMIT {
            proposals.pop_front();
        }
        proposals.push_back(proposal.clone());
        Ok(proposal)
    }

    /// Diffs two contracts this host knows: the current one, superseded ones and remembered proposals.
    pub fn calculate_permission_diff(
        &self,
        request: Value,
    ) -> Result<PermissionGraph, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let req: CalculatePermissionDiffRequest = parse(request)?;
        let mut known = authorizer.contracts().ok_or_else(internal)?;
        known.extend(
            self.ai
                .proposals
                .lock()
                .map_err(|_| internal())?
                .iter()
                .cloned(),
        );
        let find = |id: &str| {
            known
                .iter()
                .find(|c| c.id == id)
                .ok_or_else(|| envelope(ErrorCode::NotFound, "Contract not found."))
        };
        let base = req.base_contract_id.as_deref().map(find).transpose()?;
        let target = find(&req.target_contract_id)?;
        sentinel_contracts::calculate_permission_diff(base, target, &mut new_id, &utc_now())
    }

    /// Creates an `active` contract from a user-confirmed request. After an environment start it binds a
    /// fresh simulated session to it; with a chosen folder no session is active until `start_session`.
    /// This widens access, so the `contract` event is recorded first: if that fails, nothing changes.
    pub fn create_contract(&self, request: Value) -> Result<SecurityContract, ErrorEnvelope> {
        self.authorizer()?;
        let audit = self.audit()?;
        let req: CreateContractRequest = parse(request)?;
        check_create_contract(&req)?;
        let _changes = self.changes.lock().map_err(|_| internal())?;
        self.known_agent(&req.agent_id)?;
        if self.sessions.is_running() {
            return Err(envelope(ErrorCode::Conflict, "Stop the session first."));
        }
        // Read under the lock: a folder change replaces it.
        let authorizer = self.authorizer()?;
        let from_env = self.is_from_env();
        let previous = authorizer.contract().ok_or_else(internal)?;
        let workspace_root = authorizer.session().ok_or_else(internal)?.workspace_root;
        let now = utc_now();
        let id = new_id("ctr_");
        let contract = SecurityContract {
            rules: req
                .rules
                .into_iter()
                .map(|r| PolicyRule {
                    id: new_id("rul_"),
                    contract_id: id.clone(),
                    effect: r.effect,
                    action_kind: r.action_kind,
                    resource: r.resource,
                    description: r.description,
                    enabled: r.enabled,
                })
                .collect(),
            id,
            agent_id: req.agent_id,
            name: req.name,
            status: ContractStatus::Active,
            default_effect: DefaultEffect::Deny,
            intent: req.intent,
            proposal_source: None,
            approved_at: Some(now.clone()),
            // After an environment start it backs a simulated session only.
            provenance: if from_env {
                Provenance::Simulated
            } else {
                Provenance::Real
            },
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let session = if from_env {
            let mut session = simulated_session(&contract, &workspace_root);
            session.id = new_id("ses_");
            session
        } else {
            placeholder(&contract, &workspace_root)
        };
        let activated = contract_activated_event(
            &session.id,
            &contract,
            &previous.id,
            &now,
            session.provenance,
        );
        audit
            .record(&attributed(&session, activated))
            .map_err(|()| internal())?;
        authorizer.replace_contract(contract.clone(), session.clone())?;
        if from_env {
            let _ = audit.record(&session_started_event(&session, &now));
            self.sessions.changed(&session);
        }
        Ok(contract)
    }

    /// Changes the local model settings (omitted fields keep their value) and reports the state.
    pub fn configure_local_model(&self, request: Value) -> Result<LocalModelStatus, ErrorEnvelope> {
        let req: ConfigureLocalModelRequest = parse(request)?;
        if req
            .endpoint
            .as_deref()
            .is_some_and(|e| !is_loopback_endpoint(e))
        {
            return Err(envelope(
                ErrorCode::InvalidArgument,
                "Endpoint must be a loopback http URL.",
            ));
        }
        if req.model_name.as_deref().is_some_and(|n| {
            n.is_empty()
                || n.chars().count() > MAX_MODEL_NAME_CHARS
                || n.chars().any(char::is_control)
        }) {
            return Err(envelope(
                ErrorCode::InvalidArgument,
                "Model name is not valid.",
            ));
        }
        let updated = {
            let mut model = self.ai.local_model.lock().map_err(|_| internal())?;
            model.enabled = req.enabled;
            if let Some(endpoint) = req.endpoint {
                model.endpoint = endpoint;
            }
            if let Some(name) = req.model_name {
                model.model_name = Some(name);
            }
            model.last = None;
            model.clone()
        };
        self.check_local_model(updated)
    }

    /// Whether Claude Code, Codex and Antigravity are installed and signed in. Runs each tool's own status command.
    pub fn list_ai_accounts(&self) -> Result<Vec<AiAccountStatus>, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let root = authorizer.workspace_root();
        let now = utc_now();
        Ok([
            AiAccountProvider::ClaudeCode,
            AiAccountProvider::Codex,
            AiAccountProvider::Antigravity,
        ]
        .map(|provider| sentinel_ai_accounts::status(provider, root, &now))
        .into())
    }

    /// Keeps cloud keys somewhere else than the system keychain, for tests.
    pub fn with_cloud_key_store(mut self, store: Box<dyn KeyStore>) -> Self {
        self.ai.cloud = CloudModels::new(store);
        self
    }

    /// The key in the request is stored in the keychain and never returned or recorded.
    pub fn configure_cloud_model(&self, request: Value) -> Result<CloudModelStatus, ErrorEnvelope> {
        self.authorizer()?;
        let req: ConfigureCloudModelRequest = parse(request)?;
        self.ai.cloud.configure(req, &utc_now())
    }

    /// Asks each enabled provider whether its key works. A disabled one is not contacted.
    pub fn get_cloud_model_status(&self) -> Result<Vec<CloudModelStatus>, ErrorEnvelope> {
        self.authorizer()?;
        Ok(self.ai.cloud.statuses(&utc_now()))
    }

    pub fn clear_cloud_key(&self, request: Value) -> Result<CloudModelStatus, ErrorEnvelope> {
        self.authorizer()?;
        let req: ClearCloudKeyRequest = parse(request)?;
        self.ai.cloud.clear_key(req.provider, &utc_now())
    }

    pub fn get_local_model_status(&self) -> Result<LocalModelStatus, ErrorEnvelope> {
        self.check_local_model(self.local_model()?)
    }
}
