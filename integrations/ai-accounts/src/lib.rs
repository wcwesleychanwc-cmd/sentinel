//! Contract proposals drafted by the AI subscription the user already has, through the provider's
//! own installed and signed-in command-line tool: Claude Code (`claude`), Codex (`codex`) or Google
//! Antigravity (`agy`, built from its documentation and not tested against the real tool).
//!
//! Advisory only: the result is a `proposed` contract from the same `parse_proposal` gate as the
//! local model. This crate never reads, stores or asks for credentials and offers no sign-in. The
//! prompt goes over stdin, and no prompt, output or stderr is logged or put in an error.

mod process;

#[cfg(unix)]
pub use process::find_program;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use sentinel_types::{
    AiAccountProvider, AiAccountState, AiAccountStatus, ErrorCode, ErrorEnvelope,
    GenerateProposedContractRequest, ProposalSource, Provenance, SecurityContract,
};

pub const DRAFT_TIMEOUT: Duration = Duration::from_secs(90);
pub const STATUS_TIMEOUT: Duration = Duration::from_secs(10);

/// One provider tool. `binary` replaces the search for the installed tool (used by tests).
#[derive(Debug, Clone)]
pub struct Account {
    pub provider: AiAccountProvider,
    pub binary: Option<PathBuf>,
    pub status_timeout: Duration,
    pub draft_timeout: Duration,
}

impl Account {
    pub fn new(provider: AiAccountProvider) -> Self {
        Self {
            provider,
            binary: None,
            status_timeout: STATUS_TIMEOUT,
            draft_timeout: DRAFT_TIMEOUT,
        }
    }

    /// Reports whether the tool is installed and signed in. Never fails: every problem becomes a
    /// state. Nothing about the account itself is returned. A tool inside `workspace_root` is never run.
    pub fn status(&self, workspace_root: Option<&str>, now: &str) -> AiAccountStatus {
        AiAccountStatus {
            provider: self.provider,
            state: process::state(self, workspace_root),
            last_checked_at: now.to_owned(),
            provenance: Provenance::Real,
        }
    }

    /// Asks the tool for a proposal and returns it as a `proposed` contract. The intent and the
    /// workspace path are sent to the provider, so `consent_to_send_intent` must be `true`.
    ///
    /// Errors: `approval_required` without consent (nothing is started); `unsupported_platform`;
    /// `invalid_argument` for a bad workspace root, agent id, oversized intent, or a tool that is
    /// not installed or not signed in; `internal` when the tool fails or times out;
    /// `contract_invalid` for an answer that fails validation or is too large.
    pub fn propose(
        &self,
        req: &GenerateProposedContractRequest,
        workspace_root: &str,
        ids: &mut dyn FnMut(&str) -> String,
        now: &str,
    ) -> Result<SecurityContract, ErrorEnvelope> {
        if req.consent_to_send_intent != Some(true) {
            return Err(error(
                ErrorCode::ApprovalRequired,
                "sending the intent to this AI account needs consent",
            ));
        }
        if cfg!(not(unix)) {
            return Err(error(
                ErrorCode::UnsupportedPlatform,
                "AI accounts are not supported on this platform yet",
            ));
        }
        sentinel_ollama::check_request(req, workspace_root)?;
        let started = Instant::now();
        let not_ready = |message| Err(error(ErrorCode::InvalidArgument, message));
        match process::state(self, Some(workspace_root)) {
            AiAccountState::Ready => {}
            AiAccountState::NotInstalled => return not_ready("the AI tool is not installed"),
            AiAccountState::SignedOut => return not_ready("the AI tool is not signed in"),
            AiAccountState::Error => return not_ready("the AI tool is not ready"),
        }
        let left = self.draft_timeout.saturating_sub(started.elapsed());
        let text = process::draft(self, req, workspace_root, left)?;
        let mut contract = sentinel_ollama::parse_proposal(&text, req, workspace_root, ids, now)?;
        contract.proposal_source = Some(match self.provider {
            AiAccountProvider::ClaudeCode => ProposalSource::ClaudeCode,
            AiAccountProvider::Codex => ProposalSource::Codex,
            AiAccountProvider::Antigravity => ProposalSource::Antigravity,
        });
        Ok(contract)
    }
}

/// See `Account::status`.
pub fn status(
    provider: AiAccountProvider,
    workspace_root: Option<&str>,
    now: &str,
) -> AiAccountStatus {
    Account::new(provider).status(workspace_root, now)
}

/// See `Account::propose`.
pub fn propose(
    provider: AiAccountProvider,
    req: &GenerateProposedContractRequest,
    workspace_root: &str,
    ids: &mut dyn FnMut(&str) -> String,
    now: &str,
) -> Result<SecurityContract, ErrorEnvelope> {
    Account::new(provider).propose(req, workspace_root, ids, now)
}

fn error(code: ErrorCode, message: &str) -> ErrorEnvelope {
    ErrorEnvelope {
        code,
        message: message.to_owned(),
        details: None,
    }
}
