//! The backend commands as plain functions, so tests need no webview. The Rust backend decides;
//! the frontend only asks. Every failure is an `ErrorEnvelope` whose message never echoes the input.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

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
    ProtectedSession, Provenance, ReportScope, Resolution, ResolveApprovalRequest,
    RevokePermissionsRequest, RevokePermissionsResponse, RuleUsage, SecurityContract,
    SecurityEvent, SessionState, SubscribeEventsRequest, TightenContractRequest,
    TightenContractResponse,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::contracts::Ai;
use crate::events::{EventHub, Sink};
use crate::sessions::{Host, Sessions};
use crate::{ServerGuard, Slot};

// A running sandbox cannot have its file profile replaced in place.
fn changes_files(contract: &SecurityContract, ids: &[String]) -> bool {
    use sentinel_types::ActionKind::{FileDelete, FileRead, FileWrite};
    contract.rules.iter().any(|rule| {
        ids.contains(&rule.id) && matches!(rule.action_kind, FileRead | FileWrite | FileDelete)
    })
}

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
    /// Where this app keeps its data: an agent's folder must not contain it.
    data_dir: PathBuf,
    listeners: RwLock<Vec<Listener>>,
}

type Listener = Box<dyn Fn(&SecurityEvent) + Send + Sync>;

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
            data_dir: data_dir.to_owned(),
            listeners: RwLock::default(),
        })
    }

    /// For tests: an in-memory log, reports under `evidence_dir`.
    pub fn in_memory(evidence_dir: PathBuf) -> Result<Self, String> {
        let log = AuditLog::open_in_memory().map_err(|e| e.to_string())?;
        Ok(Self {
            log: Mutex::new(Some(log)),
            data_dir: evidence_dir.clone(),
            evidence_dir,
            listeners: RwLock::default(),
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
        stored.map_err(|why| eprintln!("sentinel-desktop: audit append failed: {why}"))?;
        // After the log lock is released, so a listener never holds up another append.
        if let Ok(listeners) = self.listeners.read() {
            listeners.iter().for_each(|f| f(event));
        }
        Ok(())
    }

    /// Called with every event after it is stored. It must return quickly: a decision waits for it.
    pub fn add_listener(&self, f: impl Fn(&SecurityEvent) + Send + Sync + 'static) {
        if let Ok(mut listeners) = self.listeners.write() {
            listeners.push(Box::new(f));
        }
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn data_dir(&self) -> &Path {
        &self.data_dir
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
    /// Empty until a folder is chosen: commands that need one then fail closed. Shared with the hook server.
    pub(crate) slot: Slot,
    /// `None` when the audit log is not open: audit commands then fail closed.
    audit: Option<Arc<AuditStore>>,
    /// The one agent. A new contract must name it.
    pub(crate) agent: RwLock<Option<Agent>>,
    /// True while the folder and contract are those of the environment variables, with a simulated session.
    pub(crate) from_env: AtomicBool,
    /// Serialises every change of contract, folder or session start, so each reads and changes one state.
    pub(crate) changes: Mutex<()>,
    pub(crate) ai: Ai,
    /// Why the hook server or the audit log did not start, in words for the user. Never holds a secret.
    startup_error: Option<String>,
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) host: Host,
    /// The hook server's socket, and the server itself if this state started it.
    pub(crate) server: Mutex<(Option<PathBuf>, Option<ServerGuard>)>,
    pub(crate) sessions: Arc<Sessions>,
    events: Arc<EventHub>,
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
        Self::from_slot(Arc::new(RwLock::new(authorizer)), None)
    }

    /// Over the slot a running hook server reads, listening on `socket`.
    pub(crate) fn from_slot(slot: Slot, socket: Option<PathBuf>) -> Self {
        let authorizer = slot.read().ok().and_then(|s| s.clone());
        let agent = authorizer
            .as_ref()
            .and_then(|a| a.contract())
            .map(|c| loaded_agent(c.agent_id, Provenance::Simulated));
        let events = Arc::new(EventHub::default());
        Self {
            from_env: AtomicBool::new(authorizer.is_some()),
            slot,
            audit: None,
            agent: RwLock::new(agent),
            changes: Mutex::new(()),
            ai: Ai::default(),
            startup_error: None,
            host: Host::default(),
            server: Mutex::new((socket, None)),
            sessions: Arc::new(Sessions::new(Arc::clone(&events))),
            events,
        }
    }

    /// Test seam: how sessions are launched.
    #[doc(hidden)]
    pub fn with_host(mut self, host: Host) -> Self {
        self.host = host;
        self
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
        let (events, slot) = (Arc::clone(&self.events), Arc::clone(&self.slot));
        audit.add_listener(move |event| events.recorded(event, &slot));
        self.audit = Some(audit);
        self
    }

    pub(crate) fn audit(&self) -> Result<&Arc<AuditStore>, ErrorEnvelope> {
        self.audit
            .as_ref()
            .ok_or_else(|| self.unavailable("The audit log is not available."))
    }

    pub(crate) fn authorizer(&self) -> Result<Arc<Authorizer>, ErrorEnvelope> {
        self.current().ok_or_else(|| {
            self.unavailable("Choose the folder Claude works in on the Sessions screen first.")
        })
    }

    pub(crate) fn current(&self) -> Option<Arc<Authorizer>> {
        self.slot.read().ok().and_then(|s| s.clone())
    }

    pub(crate) fn is_from_env(&self) -> bool {
        self.from_env.load(Ordering::SeqCst)
    }

    /// Returns the subscription id. `sink` is called on the delivery thread and is removed if it fails.
    pub fn subscribe_events(&self, request: Value, sink: Sink) -> Result<u32, ErrorEnvelope> {
        let filter: SubscribeEventsRequest = parse(request)?;
        self.events.subscribe(filter, sink).ok_or_else(internal)
    }

    pub fn unsubscribe_events(&self, id: u32) {
        self.events.unsubscribe(id);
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
    /// stops the session and denies its waiting approvals. The result is recorded as a `contract` event
    /// (and a `session` event for a whole revoke). Revoking only narrows access, so if recording fails the
    /// revoke still stands and a line without content goes to stderr.
    pub fn revoke_permissions(
        &self,
        request: Value,
    ) -> Result<RevokePermissionsResponse, ErrorEnvelope> {
        let _changes = self.changes.lock().map_err(|_| internal())?;
        let authorizer = self.authorizer()?;
        let audit = self.audit()?;
        let req: RevokePermissionsRequest = parse(request)?;
        let contracts = authorizer.contracts().ok_or_else(internal)?;
        match contracts.iter().position(|c| c.id == req.contract_id) {
            Some(0) => {}
            Some(_) => return Err(envelope(ErrorCode::Conflict, "Contract is not current.")),
            None => return Err(envelope(ErrorCode::NotFound, "Contract not found.")),
        }
        let response = authorizer.revoke(req.rule_ids.as_deref())?;
        let session = authorizer.session().ok_or_else(internal)?;
        let now = utc_now();
        let revoked = contract_revoked_event(
            &session.id,
            &response.contract,
            &response.revoked_rule_ids,
            &now,
            session.provenance,
        );
        let _ = audit.record(&attributed(&session, revoked));
        if req.rule_ids.is_none() || changes_files(&response.contract, &response.revoked_rule_ids) {
            // A real session is still running: `finish` records its end.
            if session.state == SessionState::Stopping && session.provenance != Provenance::Real {
                let _ = audit.record(&session_stopped_event(&session, &now));
                self.sessions.changed(&session);
            }
            self.sessions.stop_running();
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
        let _changes = self.changes.lock().map_err(|_| internal())?;
        let authorizer = self.authorizer()?;
        let audit = self.audit()?;
        let req: TightenContractRequest = parse(request)?;
        let now = utc_now();
        let response = authorizer.tighten(&req.contract_id, &req.attack_ids, &mut new_id, &now)?;
        if !response.added_rule_ids.is_empty() {
            let session = authorizer.session().ok_or_else(internal)?;
            let tightened = contract_tightened_event(
                &session.id,
                &response.contract,
                &response.added_rule_ids,
                &now,
                session.provenance,
            );
            let _ = audit.record(&attributed(&session, tightened));
            if changes_files(&response.contract, &response.added_rule_ids) {
                self.sessions.stop_running();
            }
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
        let cleared =
            outside_content_lock_event(&session.id, false, &utc_now(), session.provenance);
        self.audit()?
            .record(&attributed(&session, cleared))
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

/// Before the first session an event belongs to none: the placeholder id is not a session.
pub(crate) fn attributed(session: &ProtectedSession, mut event: SecurityEvent) -> SecurityEvent {
    if session.state == SessionState::Created {
        event.session_id = None;
    }
    event
}

/// The agent a contract names. Nothing checks that its hook is registered, so it is `unconfigured`.
pub(crate) fn loaded_agent(id: String, provenance: Provenance) -> Agent {
    let now = utc_now();
    Agent {
        id,
        kind: AgentKind::ClaudeCode,
        display_name: "Claude Code".to_owned(),
        status: AgentStatus::Unconfigured,
        provenance,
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
