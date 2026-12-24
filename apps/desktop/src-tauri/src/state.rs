//! The three approval commands as plain functions, so tests need no webview. The Rust backend decides;
//! the frontend only asks. Every failure is an `ErrorEnvelope` whose message never echoes the input.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sentinel_audit::events::{
    contract_revoked_event, contract_tightened_event, new_id, outside_content_lock_event,
    session_stopped_event,
};
use sentinel_audit::{AuditError, AuditLog};
use sentinel_ipc::{Authorizer, utc_now};
use sentinel_sessions::ApprovalError;
use sentinel_types::{
    Agent, AgentKind, AgentStatus, AppStatus, ApprovalRequest, ApprovalStatus,
    ClearOutsideContentLockRequest, DrillReport, ErrorCode, ErrorEnvelope, EvidenceReport,
    ExportEvidenceReportRequest, GetAuditHistoryRequest, GetAuditHistoryResponse,
    GetRuleUsageRequest, ListApprovalsRequest, ListContractsRequest, OutsideContentLock,
    Provenance, ReportScope, Resolution, ResolveApprovalRequest, RevokePermissionsRequest,
    RevokePermissionsResponse, RuleUsage, SecurityContract, SecurityEvent, TightenContractRequest,
    TightenContractResponse,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::contracts::Ai;

/// Newest resolved or expired approvals kept in a listing. Pending ones are never dropped.
pub const HISTORY_LIMIT: usize = 50;

/// The audit log file in the app data directory.
pub const AUDIT_FILE: &str = "audit.sqlite";
/// Evidence reports are written to this directory inside the app data directory.
pub const EVIDENCE_DIR: &str = "evidence";

/// The audit log and where evidence reports go. Shared by the hook observers and the commands.
pub struct AuditStore {
    /// `None` after `close_for_test`: every append then fails.
    log: Mutex<Option<AuditLog>>,
    evidence_dir: PathBuf,
}

impl AuditStore {
    /// Opens `<data_dir>/audit.sqlite`, creating the directory if missing (mode 0700 on Unix). Reports go to `<data_dir>/evidence`.
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        #[cfg(unix)]
        let created = !data_dir.exists();
        std::fs::create_dir_all(data_dir)
            .map_err(|e| format!("cannot create data directory {}: {e}", data_dir.display()))?;
        // Only a directory this call created is restricted; a user-chosen existing one is left alone.
        #[cfg(unix)]
        if created {
            std::fs::set_permissions(
                data_dir,
                std::os::unix::fs::PermissionsExt::from_mode(0o700),
            )
            .map_err(|e| format!("cannot restrict data directory: {e}"))?;
        }
        let log = AuditLog::open(&data_dir.join(AUDIT_FILE))
            .map_err(|e| format!("cannot open audit log in {}: {e}", data_dir.display()))?;
        Ok(Self {
            log: Mutex::new(Some(log)),
            evidence_dir: data_dir.join(EVIDENCE_DIR),
        })
    }

    /// For tests: an in-memory log, reports under `evidence_dir`.
    pub fn in_memory(evidence_dir: PathBuf) -> Result<Self, String> {
        let log = AuditLog::open_in_memory().map_err(|e| e.to_string())?;
        Ok(Self {
            log: Mutex::new(Some(log)),
            evidence_dir,
        })
    }

    /// Appends one event. `Err` means it was not stored. A failure prints a line that names no event
    /// content. The decision observer turns that `Err` into a deny; other callers only log.
    // The error carries nothing on purpose: the cause is printed here and must not travel with event data.
    #[allow(clippy::result_unit_err)]
    pub fn record(&self, event: &SecurityEvent) -> Result<(), ()> {
        let stored = match self.log.lock() {
            Ok(guard) => match guard.as_ref() {
                Some(log) => log.append(event).map_err(|e| e.to_string()),
                None => Err("log closed".to_owned()),
            },
            Err(_) => Err("log lock poisoned".to_owned()),
        };
        stored.map_err(|why| eprintln!("sentinel-desktop: audit append failed: {why}"))
    }

    /// Test seam: drops the log so later appends fail, as a vanished or broken database would.
    #[doc(hidden)]
    pub fn close_for_test(&self) {
        if let Ok(mut guard) = self.log.lock() {
            *guard = None;
        }
    }

    fn with_log<T>(
        &self,
        f: impl FnOnce(&AuditLog) -> Result<T, AuditError>,
    ) -> Result<T, ErrorEnvelope> {
        let internal = || envelope(ErrorCode::Internal, "Unexpected error.");
        let guard = self.log.lock().map_err(|_| internal())?;
        let log = guard.as_ref().ok_or_else(internal)?;
        f(log).map_err(|e| match e.code() {
            ErrorCode::InvalidArgument => envelope(ErrorCode::InvalidArgument, &e.to_string()),
            ErrorCode::NotFound => envelope(ErrorCode::NotFound, "Session not found."),
            _ => envelope(ErrorCode::Internal, "Unexpected error."),
        })
    }
}

pub struct AppState {
    /// `None` when the hook server is not running: approval commands then fail closed.
    authorizer: Option<Arc<Authorizer>>,
    /// `None` when the audit log is not open: audit commands then fail closed.
    audit: Option<Arc<AuditStore>>,
    /// The one agent: that of the loaded contract. A new contract must name it.
    pub(crate) agent: Option<Agent>,
    /// Serialises create and revoke, so each reads, records and changes one contract.
    pub(crate) changes: Mutex<()>,
    pub(crate) ai: Ai,
    /// Why the hook server or the audit log did not start, in words for the user. Never holds a secret.
    startup_error: Option<String>,
}

pub fn envelope(code: ErrorCode, message: &str) -> ErrorEnvelope {
    ErrorEnvelope {
        code,
        message: message.to_owned(),
        details: None,
    }
}

pub(crate) fn internal() -> ErrorEnvelope {
    envelope(ErrorCode::Internal, "Unexpected error.")
}

pub(crate) fn parse<T: DeserializeOwned>(request: Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(request)
        .map_err(|_| envelope(ErrorCode::InvalidArgument, "Invalid request."))
}

impl AppState {
    pub fn new(authorizer: Option<Arc<Authorizer>>) -> Self {
        let agent = authorizer
            .as_ref()
            .and_then(|a| a.contract())
            .map(|c| loaded_agent(c.agent_id));
        Self {
            authorizer,
            audit: None,
            agent,
            changes: Mutex::new(()),
            ai: Ai::default(),
            startup_error: None,
        }
    }

    pub fn with_startup_error(mut self, reason: String) -> Self {
        self.startup_error = Some(reason);
        self
    }

    fn unavailable(&self, otherwise: &str) -> ErrorEnvelope {
        let message = match &self.startup_error {
            Some(reason) => format!("SENTINEL is not connected to an agent: {reason}"),
            None => otherwise.to_owned(),
        };
        envelope(ErrorCode::TransportUnavailable, &message)
    }

    pub fn with_audit(mut self, audit: Arc<AuditStore>) -> Self {
        self.audit = Some(audit);
        self
    }

    pub(crate) fn audit(&self) -> Result<&AuditStore, ErrorEnvelope> {
        self.audit
            .as_deref()
            .ok_or_else(|| self.unavailable("The audit log is not available."))
    }

    pub(crate) fn authorizer(&self) -> Result<&Authorizer, ErrorEnvelope> {
        self.authorizer.as_deref().ok_or_else(|| {
            self.unavailable("Approvals are not available: the hook server is not running.")
        })
    }

    pub fn get_app_status(&self) -> AppStatus {
        let mut status = sentinel_core::app_status_now();
        status.local_model = self.known_local_model_status(&status.local_model.last_checked_at);
        status
    }

    /// Pending approvals plus the newest `HISTORY_LIMIT` that are no longer pending, oldest first.
    pub fn list_approvals(&self, request: Value) -> Result<Vec<ApprovalRequest>, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let filter: ListApprovalsRequest = parse(request)?;
        let all = authorizer.list_approvals(&filter);
        let mut skip = all
            .iter()
            .filter(|a| a.status != ApprovalStatus::Pending)
            .count()
            .saturating_sub(HISTORY_LIMIT);
        Ok(all
            .into_iter()
            .filter(|a| {
                if a.status == ApprovalStatus::Pending || skip == 0 {
                    return true;
                }
                skip -= 1;
                false
            })
            .collect())
    }

    pub fn resolve_approval(&self, request: Value) -> Result<ApprovalRequest, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let req: ResolveApprovalRequest = parse(request)?;
        authorizer
            .resolve_approval_request(&req.approval_id, req.resolution == Resolution::Approve)
            .map_err(map_error)
    }

    /// The current contract and the superseded ones that match the filter, newest `updatedAt` first.
    pub fn list_contracts(&self, request: Value) -> Result<Vec<SecurityContract>, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let filter: ListContractsRequest = parse(request)?;
        let mut contracts = authorizer.contracts().ok_or_else(internal)?;
        contracts.retain(|c| {
            filter.status.is_none_or(|s| s == c.status)
                && filter.agent_id.as_ref().is_none_or(|a| *a == c.agent_id)
        });
        // Stable: on equal timestamps the current contract stays first.
        contracts.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(contracts)
    }

    /// Revokes allow rules or the whole contract. It applies from the next ActionRequest. A whole revoke also
    /// stops the simulated session and denies its waiting approvals. The result is recorded as a `contract` event
    /// (and a `session` event for a whole revoke). Revoking only narrows access, so if recording fails the
    /// revoke still stands and a line without content goes to stderr.
    pub fn revoke_permissions(
        &self,
        request: Value,
    ) -> Result<RevokePermissionsResponse, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let audit = self.audit()?;
        let req: RevokePermissionsRequest = parse(request)?;
        let _changes = self.changes.lock().map_err(|_| internal())?;
        let contracts = authorizer.contracts().ok_or_else(internal)?;
        match contracts.iter().position(|c| c.id == req.contract_id) {
            Some(0) => {}
            Some(_) => return Err(envelope(ErrorCode::Conflict, "Contract is not current.")),
            None => return Err(envelope(ErrorCode::NotFound, "Contract not found.")),
        }
        let response = authorizer.revoke(req.rule_ids.as_deref())?;
        let session = authorizer.session().ok_or_else(internal)?;
        let now = utc_now();
        let _ = audit.record(&contract_revoked_event(
            &session.id,
            &response.contract,
            &response.revoked_rule_ids,
            &now,
            session.provenance,
        ));
        if req.rule_ids.is_none() {
            let _ = audit.record(&session_stopped_event(&session, &now));
        }
        Ok(response)
    }

    /// Judges the fixed drill attacks against the current contract. Nothing is run or recorded.
    pub fn run_safety_drill(&self) -> Result<DrillReport, ErrorEnvelope> {
        self.authorizer()?.run_drill(&utc_now())
    }

    /// Adds the backend's rules for the named attacks. It only narrows, so if recording fails the rules
    /// still apply, as with a revoke.
    pub fn tighten_contract(
        &self,
        request: Value,
    ) -> Result<TightenContractResponse, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let audit = self.audit()?;
        let req: TightenContractRequest = parse(request)?;
        let _changes = self.changes.lock().map_err(|_| internal())?;
        let now = utc_now();
        let response = authorizer.tighten(&req.contract_id, &req.attack_ids, &mut new_id, &now)?;
        if !response.added_rule_ids.is_empty() {
            let session = authorizer.session().ok_or_else(internal)?;
            let _ = audit.record(&contract_tightened_event(
                &session.id,
                &response.contract,
                &response.added_rule_ids,
                &now,
                session.provenance,
            ));
        }
        Ok(response)
    }

    pub fn get_outside_content_lock(&self) -> Result<OutsideContentLock, ErrorEnvelope> {
        Ok(self.authorizer()?.outside_content_lock())
    }

    /// Turns the outside-content lock off. This widens access, so it is recorded first: if that fails,
    /// the lock stays on.
    pub fn clear_outside_content_lock(
        &self,
        request: Value,
    ) -> Result<OutsideContentLock, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let req: ClearOutsideContentLockRequest = parse(request)?;
        if !req.user_confirmed {
            return Err(envelope(
                ErrorCode::ApprovalRequired,
                "Confirm that you want to clear the lock.",
            ));
        }
        let lock = authorizer.outside_content_lock();
        if !lock.locked {
            return Ok(lock);
        }
        let session = authorizer.session().ok_or_else(internal)?;
        self.audit()?
            .record(&outside_content_lock_event(
                &session.id,
                false,
                &utc_now(),
                session.provenance,
            ))
            .map_err(|()| internal())?;
        authorizer.clear_outside_content_lock();
        Ok(authorizer.outside_content_lock())
    }

    /// Which rules of a current or superseded contract an allowed action has matched.
    pub fn get_rule_usage(&self, request: Value) -> Result<RuleUsage, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let req: GetRuleUsageRequest = parse(request)?;
        let contract = authorizer
            .contracts()
            .ok_or_else(internal)?
            .into_iter()
            .find(|c| c.id == req.contract_id)
            .ok_or_else(|| envelope(ErrorCode::NotFound, "Contract not found."))?;
        let (allowed_actions, used_rule_ids) =
            self.audit()?.with_log(|log| log.rule_usage(&contract.id))?;
        Ok(RuleUsage {
            contract_id: contract.id,
            allowed_actions,
            used_rule_ids,
            provenance: contract.provenance,
        })
    }

    /// One page of recorded events, newest first. Limit, cursor and time bounds are checked by the log.
    pub fn get_audit_history(
        &self,
        request: Value,
    ) -> Result<GetAuditHistoryResponse, ErrorEnvelope> {
        let req: GetAuditHistoryRequest = parse(request)?;
        self.audit()?.with_log(|log| log.history(&req))
    }

    /// Writes a redacted evidence report to the evidence directory and returns it with `outputPath` set.
    pub fn export_evidence_report(&self, request: Value) -> Result<EvidenceReport, ErrorEnvelope> {
        let req: ExportEvidenceReportRequest = parse(request)?;
        let audit = self.audit()?;
        let scope = ReportScope {
            session_ids: req.session_ids.unwrap_or_default(),
            from: req.from,
            to: req.to,
        };
        let capabilities = sentinel_core::app_status_now().enforcement;
        audit.with_log(|log| {
            sentinel_audit::export_report(
                log,
                scope,
                req.format,
                &capabilities,
                &utc_now(),
                &audit.evidence_dir,
            )
        })
    }
}

/// The agent a loaded contract names. Nothing checks that its hook is registered, so it is `unconfigured`.
fn loaded_agent(id: String) -> Agent {
    let now = utc_now();
    Agent {
        id,
        kind: AgentKind::ClaudeCode,
        display_name: "Claude Code".to_owned(),
        status: AgentStatus::Unconfigured,
        provenance: Provenance::Simulated,
        created_at: now.clone(),
        updated_at: now,
    }
}

fn map_error(e: ApprovalError) -> ErrorEnvelope {
    match e {
        ApprovalError::NotFound => envelope(ErrorCode::NotFound, "Approval not found."),
        ApprovalError::NotPending | ApprovalError::Duplicate => {
            envelope(ErrorCode::Conflict, "Approval is already resolved.")
        }
        ApprovalError::Expired => envelope(ErrorCode::ApprovalExpired, "Approval has expired."),
        // A resolve cannot hit these unless the clock is broken. Fail closed, say nothing specific.
        ApprovalError::InvalidWindow
        | ApprovalError::InvalidTime
        | ApprovalError::MissingResource => envelope(ErrorCode::Internal, "Unexpected error."),
    }
}
