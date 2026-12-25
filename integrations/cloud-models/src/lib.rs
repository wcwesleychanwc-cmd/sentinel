//! Contract proposals drafted by a cloud provider with the user's own API key: Anthropic, OpenAI or
//! Google Gemini. An extra option. Signing in to an AI tool (`sentinel-ai-accounts`) is the main way.
//!
//! Advisory only: the result is a `proposed` contract from the same `parse_proposal` gate as the
//! local model. Off until the user turns a provider on and consents, and never a fallback. The key
//! is write-only: it lives in the operating system keychain and is never returned, logged or put in
//! an error. Settings are kept in memory only, so every provider is off again after a restart.

mod http;
mod keychain;
mod providers;
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sentinel_types::{
    ActionKind, CloudModelState, CloudModelStatus, CloudProvider, ConfigureCloudModelRequest,
    ErrorCode, ErrorEnvelope, GenerateProposedContractRequest, ModelAuthority, PolicyRuleInput,
    ProposalSource, Provenance, SecurityContract, ValidateContractRequest,
};
use zeroize::Zeroizing;

pub use keychain::Keychain;

const DRAFT_TIMEOUT: Duration = Duration::from_secs(60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_KEY_CHARS: usize = 512;
const MAX_MODEL_CHARS: usize = 100;
/// Sent in place of the real folder, which never leaves the machine.
const PLACEHOLDER_ROOT: &str = "/workspace";
const PROVIDERS: [CloudProvider; 3] = [
    CloudProvider::Anthropic,
    CloudProvider::Openai,
    CloudProvider::Gemini,
];

/// An API key. It prints nothing and is wiped when dropped.
pub struct ApiKey(Zeroizing<String>);

impl ApiKey {
    /// Visible ASCII only, so a key can never add a header line.
    pub fn new(text: Zeroizing<String>) -> Option<Self> {
        let valid = (1..=MAX_KEY_CHARS).contains(&text.len())
            && text.bytes().all(|byte| byte.is_ascii_graphic());
        valid.then_some(Self(text))
    }

    /// For a `KeyStore` and the request header only.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    /// This system has no supported keychain.
    Unsupported,
    Failed,
}

/// Where keys are kept. `account` is the provider name.
pub trait KeyStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<ApiKey>, StoreError>;
    fn set(&self, account: &str, key: &ApiKey) -> Result<(), StoreError>;
    /// Succeeds when there is nothing to delete.
    fn delete(&self, account: &str) -> Result<(), StoreError>;
}

#[derive(Clone, Default)]
struct Setting {
    /// Set exactly while the provider is enabled: enabling needs consent, revoking disables.
    consented_at: Option<String>,
    model: Option<String>,
}

/// The cloud providers' settings and keys.
pub struct CloudModels {
    store: Box<dyn KeyStore>,
    settings: Mutex<[Setting; 3]>,
    draft_timeout: Duration,
    check_timeout: Duration,
    /// A local stub in place of the provider. Exists in this crate's tests only.
    #[cfg(test)]
    stub: String,
}

impl Default for CloudModels {
    fn default() -> Self {
        Self::new(Box::new(Keychain))
    }
}

impl CloudModels {
    pub fn new(store: Box<dyn KeyStore>) -> Self {
        Self {
            store,
            settings: Mutex::default(),
            draft_timeout: DRAFT_TIMEOUT,
            check_timeout: CHECK_TIMEOUT,
            #[cfg(test)]
            stub: "http://127.0.0.1:9".to_owned(),
        }
    }

    /// Stores a key and turns a provider on or off. Withdrawn consent takes effect first, whatever
    /// else is wrong with the request.
    ///
    /// Errors: `approval_required` to enable without consent; `invalid_argument` for a bad key or
    /// model name; `unsupported_platform` to store a key without a keychain; `internal`.
    pub fn configure(
        &self,
        request: ConfigureCloudModelRequest,
        now: &str,
    ) -> Result<CloudModelStatus, ErrorEnvelope> {
        let ConfigureCloudModelRequest {
            provider,
            enabled,
            api_key,
            model_name,
            consent_to_send_intent: consent,
        } = request;
        let api_key = api_key.map(Zeroizing::new);
        let index = index(provider);
        if !consent {
            self.settings()[index].consented_at = None;
            if enabled {
                return Err(error(
                    ErrorCode::ApprovalRequired,
                    "Turning a provider on needs consent to send it the task text.",
                ));
            }
        }
        if model_name.as_deref().is_some_and(|name| !valid_model(name)) {
            return Err(error(
                ErrorCode::InvalidArgument,
                "Model name is not valid.",
            ));
        }
        if let Some(text) = api_key {
            let key = ApiKey::new(text)
                .ok_or_else(|| error(ErrorCode::InvalidArgument, "The API key is not valid."))?;
            self.store
                .set(providers::name(provider), &key)
                .map_err(store_error)?;
        }
        {
            let setting = &mut self.settings()[index];
            if model_name.is_some() {
                setting.model = model_name;
            }
            if enabled {
                setting.consented_at.get_or_insert_with(|| now.to_owned());
            } else {
                setting.consented_at = None;
            }
        }
        Ok(self.status(provider, now))
    }

    /// Deletes the stored key and turns the provider off.
    pub fn clear_key(
        &self,
        provider: CloudProvider,
        now: &str,
    ) -> Result<CloudModelStatus, ErrorEnvelope> {
        // Off first, so it stays off if the keychain fails.
        self.settings()[index(provider)].consented_at = None;
        match self.store.delete(providers::name(provider)) {
            Ok(()) | Err(StoreError::Unsupported) => Ok(self.status(provider, now)),
            Err(failed) => Err(store_error(failed)),
        }
    }

    /// One entry per provider. An enabled provider with a key is asked for its model list, which
    /// sends the key and nothing else. A provider that is off causes no network call.
    pub fn statuses(&self, now: &str) -> Vec<CloudModelStatus> {
        PROVIDERS.map(|provider| self.status(provider, now)).into()
    }

    fn status(&self, provider: CloudProvider, now: &str) -> CloudModelStatus {
        let key = self.store.get(providers::name(provider));
        let key_configured = matches!(key, Ok(Some(_)));
        let state = match (self.setting(provider).consented_at, key) {
            (None, _) => CloudModelState::Disabled,
            (Some(_), Ok(None) | Err(StoreError::Unsupported)) => CloudModelState::KeyMissing,
            (Some(_), Err(StoreError::Failed)) => CloudModelState::Error,
            (Some(_), Ok(Some(key))) => self.check(provider, &key),
        };
        // Read again: consent may have been withdrawn during the check.
        let setting = self.setting(provider);
        CloudModelStatus {
            provider,
            state: if setting.consented_at.is_none() {
                CloudModelState::Disabled
            } else {
                state
            },
            key_configured,
            model_name: setting.model,
            consented_at: setting.consented_at,
            authority: ModelAuthority::Advisory,
            last_checked_at: now.to_owned(),
            provenance: Provenance::Real,
        }
    }

    fn check(&self, provider: CloudProvider, key: &ApiKey) -> CloudModelState {
        let url = format!("{}{}", self.base(provider), providers::check_path(provider));
        match http::send(provider, &url, key, None, self.check_timeout) {
            Ok((200, _)) => CloudModelState::Ready,
            Err(http::SendError::Unreachable) => CloudModelState::Unreachable,
            _ => CloudModelState::Error,
        }
    }

    /// Asks `req.cloud_provider` for a proposal and returns it as a `proposed` contract. Only the
    /// intent, the fixed instruction and the schema are sent: the workspace path is replaced.
    ///
    /// Errors: `approval_required` when the provider is not enabled with consent (no key is read and
    /// nothing is sent), also when consent is withdrawn before the answer arrives;
    /// `invalid_argument` for a bad request, no key, or a refused key or model; `internal` when the
    /// provider cannot be reached, fails or does not finish; `contract_invalid` for an answer that
    /// fails validation or is too large.
    pub fn propose(
        &self,
        req: &GenerateProposedContractRequest,
        workspace_root: &str,
        ids: &mut dyn FnMut(&str) -> String,
        now: &str,
    ) -> Result<SecurityContract, ErrorEnvelope> {
        let provider = req
            .cloud_provider
            .ok_or_else(|| error(ErrorCode::InvalidArgument, "No cloud provider was named."))?;
        sentinel_ollama::check_request(req, workspace_root)?;
        let setting = self.setting(provider);
        let no_consent = || {
            error(
                ErrorCode::ApprovalRequired,
                "No consent to send the intent to this provider.",
            )
        };
        let consented_at = setting.consented_at.ok_or_else(no_consent)?;
        let key = self
            .store
            .get(providers::name(provider))
            .map_err(store_error)?
            .ok_or_else(|| {
                error(
                    ErrorCode::InvalidArgument,
                    "No API key is saved for this provider.",
                )
            })?;
        let root = workspace_root.trim_end_matches('/');
        let user = sentinel_ollama::user_message(
            PLACEHOLDER_ROOT,
            &req.intent.replace(root, PLACEHOLDER_ROOT),
        );
        let model = setting
            .model
            .as_deref()
            .unwrap_or(providers::default_model(provider));
        let (path, body) = providers::draft_request(provider, model, &user);
        // The last look before anything leaves the machine.
        if self.setting(provider).consented_at.as_ref() != Some(&consented_at) {
            return Err(no_consent());
        }
        let url = format!("{}{path}", self.base(provider));
        let answer = http::send(provider, &url, &key, Some(&body), self.draft_timeout);
        if self.setting(provider).consented_at.as_ref() != Some(&consented_at) {
            return Err(no_consent());
        }
        let text = match answer {
            Ok((200, body)) => providers::answer_text(provider, &body).ok_or_else(|| {
                error(
                    ErrorCode::Internal,
                    "The provider did not return a complete answer.",
                )
            })?,
            Ok((status, body)) => return Err(http_error(provider, status, &body)),
            Err(http::SendError::TooLarge) => {
                return Err(error(
                    ErrorCode::ContractInvalid,
                    "The AI answer is too large.",
                ));
            }
            Err(http::SendError::Unreachable) => {
                return Err(error(
                    ErrorCode::Internal,
                    "The provider could not be reached or took too long.",
                ));
            }
        };
        let contract = sentinel_ollama::parse_proposal(&text, req, PLACEHOLDER_ROOT, ids, now)?;
        in_workspace(contract, root)
    }

    fn settings(&self) -> MutexGuard<'_, [Setting; 3]> {
        // Every write is a single assignment, so a poisoned lock still holds sound settings.
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn setting(&self, provider: CloudProvider) -> Setting {
        self.settings()[index(provider)].clone()
    }

    #[cfg(not(test))]
    fn base(&self, provider: CloudProvider) -> &str {
        providers::host(provider)
    }

    #[cfg(test)]
    fn base(&self, _: CloudProvider) -> &str {
        &self.stub
    }
}

/// Puts the real folder back into the file rules, then validates the contract as it will be shown.
fn in_workspace(
    mut contract: SecurityContract,
    root: &str,
) -> Result<SecurityContract, ErrorEnvelope> {
    for rule in &mut contract.rules {
        if matches!(
            rule.action_kind,
            ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
        ) && let Some(rest) = rule.resource.strip_prefix(PLACEHOLDER_ROOT)
        {
            rule.resource = format!("{root}{rest}");
        }
    }
    let check = ValidateContractRequest {
        agent_id: contract.agent_id.clone(),
        name: contract.name.clone(),
        rules: contract
            .rules
            .iter()
            .map(|rule| PolicyRuleInput {
                effect: rule.effect,
                action_kind: rule.action_kind,
                resource: rule.resource.clone(),
                description: rule.description.clone(),
                enabled: rule.enabled,
            })
            .collect(),
    };
    if !sentinel_contracts::validate_contract(&check).valid {
        return Err(error(
            ErrorCode::ContractInvalid,
            "The AI draft is not valid for this folder.",
        ));
    }
    contract.proposal_source = Some(ProposalSource::CloudModel);
    Ok(contract)
}

fn index(provider: CloudProvider) -> usize {
    match provider {
        CloudProvider::Anthropic => 0,
        CloudProvider::Openai => 1,
        CloudProvider::Gemini => 2,
    }
}

/// The name goes into a URL path.
fn valid_model(name: &str) -> bool {
    (1..=MAX_MODEL_CHARS).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
}

/// Fixed sentences: a provider's error body can echo the request, so it is never shown.
fn http_error(provider: CloudProvider, status: u16, body: &[u8]) -> ErrorEnvelope {
    if providers::key_refused(provider, status, body) {
        return error(
            ErrorCode::InvalidArgument,
            "The provider refused the API key.",
        );
    }
    match status {
        404 => error(
            ErrorCode::InvalidArgument,
            "The provider does not know this model.",
        ),
        429 => error(
            ErrorCode::Internal,
            "The provider's rate or spending limit was reached.",
        ),
        _ => error(ErrorCode::Internal, "The provider request failed."),
    }
}

fn store_error(failed: StoreError) -> ErrorEnvelope {
    match failed {
        StoreError::Unsupported => error(
            ErrorCode::UnsupportedPlatform,
            "Keeping API keys is not supported on this system yet.",
        ),
        StoreError::Failed => error(
            ErrorCode::Internal,
            "The system keychain could not be used.",
        ),
    }
}

fn error(code: ErrorCode, message: &str) -> ErrorEnvelope {
    ErrorEnvelope {
        code,
        message: message.to_owned(),
        details: None,
    }
}
