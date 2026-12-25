use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use sentinel_contracts::revoke_permissions;
use sentinel_policy::EVALUATOR_VERSION;
use sentinel_policy::{Verdict, evaluate, search_root_verdict};
use sentinel_sandbox::{Context, Workspace, normalize, normalize_network};
use sentinel_sessions::{ApprovalError, ApprovalQueue};
use sentinel_types::{
    ActionKind, ActionRequest, ActionSource, ApprovalRequest, ApprovalStatus, ContractStatus,
    Effect, ErrorCode, ErrorEnvelope, ListApprovalsRequest, OutsideContentLock, PolicyDecision,
    ProtectedSession, Provenance, ReasonCode, Resolution, RevokePermissionsResponse,
    SecurityContract, SessionState,
};

use crate::guidance::guidance;
use crate::{
    ApprovalNotice, DEFAULT_APPROVAL_WINDOW_SECS, HookRequest, HookResponse, MAX_MESSAGE_BYTES,
    PROTOCOL_VERSION, Rejection, utc_now,
};

/// Longest sleep between expiry checks while waiting. A decision wakes the waiter at once.
const POLL: Duration = Duration::from_millis(250);

/// Called with (approval id, action kind, tool name) when an approval opens. Never gets the resource.
type ApprovalObserver = Box<dyn Fn(&str, ActionKind, &str) + Send + Sync>;
/// Called once per `authorize` that got past the version and token checks, with the session id and the final decision.
/// `Err` means it could not be recorded: an allow then becomes a deny.
type DecisionObserver = Box<dyn Fn(&str, &PolicyDecision) -> Result<(), ()> + Send + Sync>;
/// Called when an approval opens (pending) and again when it ends (approved, denied or expired).
type NoticeObserver = Box<dyn Fn(&ApprovalNotice) + Send + Sync>;
/// Called for a request refused before it was authenticated.
type RejectionObserver = Box<dyn Fn(Rejection) + Send + Sync>;
/// Called each time the outside-content lock goes from off to on, with the session id.
type LockObserver = Box<dyn Fn(&str) + Send + Sync>;

/// Set while the agent may hold text from outside, which can carry instructions.
#[derive(Default)]
struct OutsideContent {
    /// When and by what the lock was first turned on. `None` while it is off.
    on: Option<(String, String)>,
    /// Sites and tools allowed since the last clear.
    allowed: BTreeSet<(ActionKind, String)>,
}

/// Newest superseded contracts kept for listing and diffing.
const SUPERSEDED_LIMIT: usize = 20;

/// The session and contract a request is judged against. Replaced whole by `revoke` and `replace_contract`,
/// never edited in place.
pub(crate) struct Live {
    pub(crate) session: ProtectedSession,
    pub(crate) contract: SecurityContract,
    /// Earlier contracts, newest first. Never judged against.
    pub(crate) superseded: Vec<SecurityContract>,
    /// What a hook request of this session must present. Here so session and token change together.
    pub(crate) token: String,
}

/// Why an approval of `session_id` can no longer be used under `live`, or `None` if it still can.
fn voided(live: &Live, session_id: &str) -> Option<(&'static str, ReasonCode)> {
    if live.session.id != session_id {
        Some(("The contract was replaced.", ReasonCode::NoApprovedContract))
    } else if live.contract.status == ContractStatus::Revoked {
        Some(("The contract was revoked.", ReasonCode::Revoked))
    } else if live.session.state != SessionState::Active {
        Some(("The session is not active.", ReasonCode::SessionNotActive))
    } else {
        None
    }
}

/// True if a deny only says that no allow rule matched. Under an alias that restricts nothing.
fn unmatched(v: &Verdict) -> bool {
    v.effect == Effect::Deny
        && matches!(
            v.reason_code,
            ReasonCode::NoMatchingAllow | ReasonCode::Revoked
        )
}

/// Order for keeping the strictest verdict: a rule that denies also outranks a plain miss, so it is reported.
fn strictness(v: &Verdict) -> u8 {
    match v.effect {
        Effect::Allow => 0,
        Effect::RequireApproval => 1,
        Effect::Deny if unmatched(v) => 2,
        Effect::Deny => 3,
    }
}

/// Why `judge` refused, where the reason code alone does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Block {
    /// The resource could not be normalized.
    Unnormalized,
    /// A write to the agent's own settings.
    AgentSettings,
    /// Every other verdict, allows included: the reason code says it.
    Rules,
}

/// The contract's answer to one request, before any approval wait, lock or record.
pub(crate) struct Judged {
    pub(crate) verdict: Verdict,
    block: Block,
    /// The action and every name it goes by. `None` when refused before the rules were asked.
    action: Option<(ActionRequest, (String, Vec<String>))>,
}

fn refused(block: Block, code: ReasonCode, reason: &str, contract_id: &str) -> Judged {
    Judged {
        verdict: Verdict {
            effect: Effect::Deny,
            reason_code: code,
            reason: reason.to_owned(),
            matched_rule_ids: Vec::new(),
            contract_id: Some(contract_id.to_owned()),
        },
        block,
        action: None,
    }
}

pub(crate) fn internal() -> ErrorEnvelope {
    ErrorEnvelope {
        code: ErrorCode::Internal,
        message: "Unexpected error.".to_owned(),
        details: None,
    }
}

/// Holds one session and its contract and answers hook requests.
/// A `require_approval` verdict blocks the caller until `resolve_approval` decides or the window ends.
///
/// Lock order where both are held: `live`, then `approvals`. `outside` is never held with another.
///
/// The contract and session sit behind a lock so `revoke` and `replace_contract` can change them while the server runs. Each request
/// takes one snapshot when it starts, so it is judged against a single consistent state: a request that
/// already has its verdict is not changed by a later revoke, and the next request sees the revoke.
pub struct Authorizer {
    pub(crate) live: RwLock<Arc<Live>>,
    workspace: Workspace,
    /// The user's home folder, which the safety drill aims some attacks at.
    pub(crate) home: String,
    outside: Mutex<OutsideContent>,
    lock_observer: Option<LockObserver>,
    counter: AtomicU64,
    approvals: Mutex<ApprovalQueue>,
    wake: Condvar,
    window_secs: u32,
    observer: Option<ApprovalObserver>,
    decision_observer: Option<DecisionObserver>,
    notice_observer: Option<NoticeObserver>,
    rejection_observer: Option<RejectionObserver>,
}

/// Ids restart at zero in every process, so start past the previous run's: milliseconds since the
/// epoch shifted left by 20 bits (about 1M requests per millisecond of gap before two runs could collide).
fn id_base() -> u64 {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    ms << 20
}

/// Requests are judged by their resolved path, so a rule for the home folder must name that.
fn resolved(home: String) -> String {
    std::fs::canonicalize(&home)
        .ok()
        .and_then(|p| p.into_os_string().into_string().ok())
        .unwrap_or(home)
}

/// Compares without an early exit on the first differing byte.
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

impl Authorizer {
    pub fn new(
        session: ProtectedSession,
        contract: SecurityContract,
        token: String,
        workspace: Workspace,
    ) -> Self {
        Self {
            live: RwLock::new(Arc::new(Live {
                session,
                contract,
                superseded: Vec::new(),
                token,
            })),
            workspace,
            home: resolved(std::env::var("HOME").unwrap_or_else(|_| "/root".to_owned())),
            outside: Mutex::new(OutsideContent::default()),
            lock_observer: None,
            counter: AtomicU64::new(id_base()),
            approvals: Mutex::new(ApprovalQueue::default()),
            wake: Condvar::new(),
            window_secs: DEFAULT_APPROVAL_WINDOW_SECS,
            observer: None,
            decision_observer: None,
            notice_observer: None,
            rejection_observer: None,
        }
    }

    /// Approval window in seconds. A value outside the queue's 1 to 600 limit makes every approval request deny.
    pub fn with_approval_window(mut self, secs: u32) -> Self {
        self.window_secs = secs;
        self
    }

    /// Reports each opened approval, so a backend can tell its operator what to decide.
    pub fn with_approval_observer(
        mut self,
        f: impl Fn(&str, ActionKind, &str) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(Box::new(f));
        self
    }

    /// Reports the final `PolicyDecision` of every authenticated request, exactly once, after any approval
    /// wait (approved allows; denied or expired denies). It carries no resource, command or token.
    /// Fail closed: if `f` returns `Err` (the decision could not be recorded), an allow is answered as a deny
    /// ("audit log unavailable"). A deny that fails to record stays a deny.
    pub fn with_decision_observer(
        mut self,
        f: impl Fn(&str, &PolicyDecision) -> Result<(), ()> + Send + Sync + 'static,
    ) -> Self {
        self.decision_observer = Some(Box::new(f));
        self
    }

    /// Reports an approval opening and ending. The notice has ids and a status only, never the summary
    /// (which holds the raw resource).
    pub fn with_approval_notice_observer(
        mut self,
        f: impl Fn(&ApprovalNotice) + Send + Sync + 'static,
    ) -> Self {
        self.notice_observer = Some(Box::new(f));
        self
    }

    /// Reports a request refused for a bad protocol version or token. No decision exists for these:
    /// nothing was evaluated, and an unauthenticated caller must not add decisions to the record.
    pub fn with_rejection_observer(
        mut self,
        f: impl Fn(Rejection) + Send + Sync + 'static,
    ) -> Self {
        self.rejection_observer = Some(Box::new(f));
        self
    }

    /// Home folder for the safety drill, instead of `$HOME`.
    pub fn with_home(mut self, home: impl Into<String>) -> Self {
        self.home = resolved(home.into());
        self
    }

    /// Reports the outside-content lock going on. It only tightens, so there is nothing to fail.
    pub fn with_outside_content_observer(
        mut self,
        f: impl Fn(&str) + Send + Sync + 'static,
    ) -> Self {
        self.lock_observer = Some(Box::new(f));
        self
    }

    /// The lock as it is now. A poisoned lock reads as on.
    pub fn outside_content_lock(&self) -> OutsideContentLock {
        let provenance = self
            .snapshot()
            .map_or(Provenance::Simulated, |l| l.session.provenance);
        let (locked, on) = match self.outside.lock() {
            Ok(state) => (state.on.is_some(), state.on.clone()),
            Err(_) => (true, None),
        };
        let (locked_at, source) = on.unzip();
        OutsideContentLock {
            locked,
            locked_at,
            source,
            provenance,
        }
    }

    /// Turns the lock off and forgets the allowed sites. This WIDENS access: the app confirms with the user
    /// and records it first. The hook socket has no such command. Open approvals stay open.
    pub fn clear_outside_content_lock(&self) {
        if let Ok(mut state) = self.outside.lock() {
            *state = OutsideContent::default();
        }
    }

    /// True if the lock turns an allow of this into an approval.
    fn held_by_outside_content(&self, kind: ActionKind, resource: &str) -> bool {
        if !matches!(
            kind,
            ActionKind::ShellExec | ActionKind::NetworkConnect | ActionKind::McpCall
        ) {
            return false;
        }
        let Ok(state) = self.outside.lock() else {
            return true;
        };
        state.on.is_some()
            && (kind == ActionKind::ShellExec
                || !state.allowed.contains(&(kind, resource.to_owned())))
    }

    /// A fetch or tool call was allowed. Called before the answer leaves, so the lock is on before the
    /// agent can read what comes back. A request judged earlier was made without that content.
    fn saw_outside_content(&self, session_id: &str, kind: ActionKind, resource: String) {
        if !matches!(kind, ActionKind::NetworkConnect | ActionKind::McpCall) {
            return;
        }
        let turned_on = {
            let Ok(mut state) = self.outside.lock() else {
                return;
            };
            state.allowed.insert((kind, resource.clone()));
            let was_off = state.on.is_none();
            state.on.get_or_insert_with(|| (utc_now(), resource));
            was_off
        };
        if turned_on && let Some(observer) = &self.lock_observer {
            observer(session_id);
        }
    }

    /// Approves or denies a pending approval and wakes its waiting request. Backend side only: the
    /// hook socket has no such command, because the agent can reach the socket and holds the token.
    pub fn resolve_approval(&self, id: &str, approve: bool) -> Result<(), ApprovalError> {
        self.resolve_approval_request(id, approve).map(|_| ())
    }

    /// Like `resolve_approval`, and returns the approval with its final status.
    pub fn resolve_approval_request(
        &self,
        id: &str,
        approve: bool,
    ) -> Result<ApprovalRequest, ApprovalError> {
        let resolution = if approve {
            Resolution::Approve
        } else {
            Resolution::Deny
        };
        let mut queue = self.approvals.lock().map_err(|_| ApprovalError::NotFound)?;
        let result = queue.resolve(id, resolution, &utc_now()).cloned();
        drop(queue);
        self.wake.notify_all();
        result
    }

    /// Every approval matching `filter`, any status, in id order (oldest first). Overdue pending ones show as expired.
    pub fn list_approvals(&self, filter: &ListApprovalsRequest) -> Vec<ApprovalRequest> {
        let Ok(mut queue) = self.approvals.lock() else {
            return Vec::new();
        };
        queue.expire_due(&utc_now());
        queue.list(filter).into_iter().cloned().collect()
    }

    /// Approvals still waiting for a decision.
    pub fn pending_approvals(&self) -> Vec<ApprovalRequest> {
        let Ok(mut queue) = self.approvals.lock() else {
            return Vec::new();
        };
        queue.expire_due(&utc_now());
        pending(&queue).into_iter().cloned().collect()
    }

    /// The state to judge one request against. `None` if the lock is poisoned, which denies.
    fn snapshot(&self) -> Option<Arc<Live>> {
        self.live.read().ok().map(|g| Arc::clone(&g))
    }

    /// The current contract. `None` only if the lock is poisoned.
    pub fn contract(&self) -> Option<SecurityContract> {
        self.snapshot().map(|l| l.contract.clone())
    }

    /// Whether the egress proxy may connect: only while the session is active, to the two hosts Claude Code itself
    /// needs or to what the contract does not deny (the hook does the asking).
    pub fn allows_egress(&self, host: &str, port: u16) -> bool {
        let Ok(target) = normalize_network(&format!("{host}:{port}"), None) else {
            return false;
        };
        let Some(live) = self.snapshot() else {
            return false;
        };
        if live.session.state != SessionState::Active {
            return false;
        }
        if matches!(
            target.as_str(),
            "api.anthropic.com:443" | "platform.claude.com:443"
        ) {
            return true;
        }
        let action = ActionRequest {
            id: "act_egress".into(),
            session_id: live.session.id.clone(),
            agent_id: live.session.agent_id.clone(),
            action_kind: ActionKind::NetworkConnect,
            resource: target.clone(),
            normalized_resource: Some(target),
            source: ActionSource::ClaudeCodeHook,
            payload_summary: None,
            requested_at: utc_now(),
            provenance: live.session.provenance,
        };
        evaluate(&action, Some(&live.session), Some(&live.contract)).effect != Effect::Deny
    }

    /// The current session. `None` only if the lock is poisoned.
    pub fn session(&self) -> Option<ProtectedSession> {
        self.snapshot().map(|l| l.session.clone())
    }

    /// The current contract followed by the superseded ones (newest first), from one snapshot.
    pub fn contracts(&self) -> Option<Vec<SecurityContract>> {
        self.snapshot().map(|l| {
            std::iter::once(&l.contract)
                .chain(&l.superseded)
                .cloned()
                .collect()
        })
    }

    /// The canonical workspace directory. `None` if it is not valid UTF-8.
    pub fn workspace_root(&self) -> Option<&str> {
        self.workspace.root().to_str()
    }

    /// Makes `contract` and `session` the state every later request is judged against. The old contract is
    /// kept as `superseded` (a revoked one stays revoked) and every open approval of the old session is denied
    /// before the new state is visible. `session` must have a new id. This WIDENS access: the caller confirms
    /// with the user, validates and records the audit event before calling.
    pub fn replace_contract(
        &self,
        contract: SecurityContract,
        session: ProtectedSession,
    ) -> Result<(), ErrorEnvelope> {
        {
            let mut live = self.live.write().map_err(|_| internal())?;
            let mut old = live.contract.clone();
            if old.status == ContractStatus::Active {
                old.status = ContractStatus::Superseded;
                old.updated_at = contract.updated_at.clone();
            }
            let superseded = std::iter::once(old)
                .chain(live.superseded.iter().cloned())
                .take(SUPERSEDED_LIMIT)
                .collect();
            self.cancel_approvals(&live.session.id);
            let token = live.token.clone();
            *live = Arc::new(Live {
                session,
                contract,
                superseded,
                token,
            });
        }
        self.wake.notify_all();
        Ok(())
    }

    /// Called with the `live` write lock held, so no approval of this session can be resolved in between
    /// the cancel and the state change. A poisoned queue already denies every approval.
    fn cancel_approvals(&self, session_id: &str) {
        if let Ok(mut queue) = self.approvals.lock() {
            queue.cancel_for_session(session_id);
        }
    }

    /// Revokes allow rules (`rule_ids`) or the whole contract (`None`), through
    /// `sentinel_contracts::revoke_permissions`. On success the narrower contract replaces the old one before
    /// this returns, so the next `authorize` sees it. An error changes nothing. A whole-contract revoke also
    /// moves the simulated session to `stopping`, so every later request is denied, and denies every pending or
    /// approved-but-unused approval of that session at once (their waiters answer a deny). A request that has
    /// already been evaluated and is not waiting on an approval keeps the answer it got.
    /// The caller records the audit event: this method only changes state.
    pub fn revoke(
        &self,
        rule_ids: Option<&[String]>,
    ) -> Result<RevokePermissionsResponse, ErrorEnvelope> {
        let now = utc_now();
        let response = {
            // The write lock spans read, check and swap, so two revokes cannot overwrite each other.
            let mut live = self.live.write().map_err(|_| internal())?;
            let response = revoke_permissions(&live.contract, rule_ids, &now)?;
            let mut session = live.session.clone();
            if rule_ids.is_none() {
                if session.state == SessionState::Active {
                    session.state = SessionState::Stopping;
                }
                self.cancel_approvals(&session.id);
            }
            let (superseded, token) = (live.superseded.clone(), live.token.clone());
            *live = Arc::new(Live {
                session,
                contract: response.contract.clone(),
                superseded,
                token,
            });
            response
        };
        if rule_ids.is_none() {
            self.wake.notify_all();
        }
        Ok(response)
    }

    fn notify(&self, approval_id: &str, session_id: &str, status: ApprovalStatus) {
        if let Some(observer) = &self.notice_observer {
            observer(&ApprovalNotice {
                approval_id: approval_id.to_owned(),
                session_id: session_id.to_owned(),
                status,
            });
        }
    }

    /// Opens an approval for `action` and blocks until it is decided or expires. Allows only when
    /// `consume` allows; every error path denies. Returns the response, its reason code and the approval id.
    /// `unchanged` is asked after the wait: false means the request no longer is what was judged.
    fn await_approval(
        &self,
        n: u64,
        action: &ActionRequest,
        tool: &str,
        unchanged: impl Fn() -> bool,
    ) -> (HookResponse, ReasonCode, Option<String>) {
        let id = format!("apr_{n:026}");
        let unavailable = || {
            (
                HookResponse::deny("approval unavailable"),
                ReasonCode::EvaluatorError,
                None,
            )
        };
        let window = self.window_secs;
        {
            // Held across the insert: the request was judged under an earlier snapshot, and a revoke or
            // replace since then has already cancelled the approvals it knew about.
            let Ok(live) = self.live.read() else {
                return unavailable();
            };
            if let Some((reason, code)) = voided(&live, &action.session_id) {
                return (HookResponse::deny(reason), code, None);
            }
            let Ok(mut queue) = self.approvals.lock() else {
                return unavailable();
            };
            if queue
                .request(id.clone(), action, Some(window), &utc_now())
                .is_err()
            {
                return unavailable();
            }
        }
        if let Some(observer) = &self.observer {
            observer(&id, action.action_kind, tool);
        }
        self.notify(&id, &action.session_id, ApprovalStatus::Pending);
        // Backstop if the wall clock is broken and expiry never fires.
        let deadline = Instant::now() + Duration::from_secs(u64::from(window) + 2);
        let Ok(mut queue) = self.approvals.lock() else {
            return unavailable();
        };
        loop {
            queue.expire_due(&utc_now());
            if !pending(&queue).iter().any(|a| a.id == id) {
                break;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            queue = match self.wake.wait_timeout(queue, left.min(POLL)) {
                Ok((guard, _)) => guard,
                Err(_) => return unavailable(),
            };
        }
        drop(queue);
        // Filesystem work: before the locks, and right before the approval is used.
        let same = unchanged();
        // Consume under the `live` lock, so no revoke or replace can slip in between the check and the allow.
        let Ok(live) = self.live.read() else {
            return unavailable();
        };
        let Ok(mut queue) = self.approvals.lock() else {
            return unavailable();
        };
        let resolved = queue
            .list(&ListApprovalsRequest {
                status: None,
                session_id: None,
            })
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.status);
        let denied = resolved == Some(ApprovalStatus::Denied);
        let voided = voided(&live, &action.session_id);
        let changed = !same && voided.is_none() && resolved == Some(ApprovalStatus::Approved);
        if changed {
            queue.cancel(&id);
        }
        let allowed =
            voided.is_none() && same && queue.consume(&id, &action.id, &utc_now()) == Effect::Allow;
        drop(queue);
        drop(live);
        let (resp, code, status) = if allowed {
            (
                HookResponse::new(Effect::Allow, "Approved."),
                ReasonCode::ApprovalRequired,
                ApprovalStatus::Approved,
            )
        } else if let Some((reason, code)) = voided {
            // The queue reads a cancelled approval as expired.
            (HookResponse::deny(reason), code, ApprovalStatus::Expired)
        } else if changed {
            (
                HookResponse::deny("The path changed while waiting for approval."),
                ReasonCode::EvaluatorError,
                ApprovalStatus::Expired,
            )
        } else if denied {
            (
                HookResponse::deny("Approval was denied."),
                ReasonCode::ApprovalDenied,
                ApprovalStatus::Denied,
            )
        } else {
            (
                HookResponse::deny("Approval expired."),
                ReasonCode::ApprovalExpired,
                ApprovalStatus::Expired,
            )
        };
        self.notify(&id, &action.session_id, status);
        (resp, code, Some(id))
    }

    /// The normalized resource and, for a file action, every other name the request passes through.
    fn names(&self, req: &HookRequest) -> Result<(String, Vec<String>), ()> {
        match req.action_kind {
            // The sandbox has no MCP normalizer; the evaluator validates the name itself.
            ActionKind::McpCall => Ok((req.raw_resource.clone(), Vec::new())),
            // The hook never sends these; deny rather than guess.
            ActionKind::SecretAccess | ActionKind::FileDelete => Err(()),
            kind => {
                let ctx = Context {
                    workspace: self.workspace.clone(),
                    cwd: req.cwd.clone(),
                };
                let normalized = normalize(kind, &req.raw_resource, &ctx).map_err(|_| ())?;
                let aliases = match kind {
                    ActionKind::FileRead | ActionKind::FileWrite => self
                        .workspace
                        .aliases(&req.raw_resource, &req.cwd)
                        .map_err(|_| ())?,
                    _ => Vec::new(),
                };
                Ok((normalized, aliases))
            }
        }
    }

    /// No contract can allow this: the hook is registered there, so a write could turn it off.
    fn writes_agent_settings(&self, kind: ActionKind, names: &(String, Vec<String>)) -> bool {
        kind == ActionKind::FileWrite
            && std::iter::once(&names.0)
                .chain(&names.1)
                .any(|p| self.workspace.is_agent_settings(p))
    }

    fn reject(&self, why: Rejection, reason: &str) -> HookResponse {
        if let Some(observer) = &self.rejection_observer {
            observer(why);
        }
        HookResponse::deny(reason)
    }

    pub fn authorize(&self, req: &HookRequest) -> HookResponse {
        if req.version != PROTOCOL_VERSION {
            return self.reject(
                Rejection::UnsupportedVersion,
                "unsupported protocol version",
            );
        }
        let Some(live) = self.snapshot() else {
            return HookResponse::deny("state unavailable");
        };
        // An empty configured token never authenticates anyone.
        if live.token.is_empty() || !ct_eq(live.token.as_bytes(), req.session_token.as_bytes()) {
            return self.reject(Rejection::InvalidToken, "invalid session token");
        }
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let (mut resp, decision, block, resource) = self.decide(n, req, &live);
        if let Some(observer) = &self.decision_observer
            && observer(&live.session.id, &decision).is_err()
            && resp.effect == Effect::Allow
        {
            return HookResponse::deny("audit log unavailable");
        }
        if resp.effect == Effect::Allow
            && let Some(resource) = resource
        {
            self.saw_outside_content(&live.session.id, req.action_kind, resource);
        }
        // After the decision is built and recorded: the guidance is for the agent only.
        if resp.effect == Effect::Deny
            && let Some(now) = self.snapshot()
        {
            resp.guidance = guidance(
                block,
                decision.reason_code,
                req.action_kind,
                &req.tool_name,
                &now.contract.rules,
            );
        }
        resp
    }

    /// What the contract says about `req`. No side effect: no id, observer, approval or state change.
    pub(crate) fn judge(&self, req: &HookRequest, live: &Live, action_id: String) -> Judged {
        let cid = &live.contract.id;
        let Ok(names) = self.names(req) else {
            return refused(
                Block::Unnormalized,
                ReasonCode::EvaluatorError,
                "resource could not be normalized",
                cid,
            );
        };
        if self.writes_agent_settings(req.action_kind, &names) {
            return refused(
                Block::AgentSettings,
                ReasonCode::ExplicitDeny,
                "Agent settings are protected.",
                cid,
            );
        }
        let action = ActionRequest {
            id: action_id,
            session_id: live.session.id.clone(),
            agent_id: live.session.agent_id.clone(),
            action_kind: req.action_kind,
            resource: req.raw_resource.clone(),
            normalized_resource: Some(names.0.clone()),
            source: ActionSource::ClaudeCodeHook,
            payload_summary: None,
            requested_at: utc_now(),
            provenance: live.session.provenance,
        };
        let mut v = evaluate(&action, Some(&live.session), Some(&live.contract));
        // Grep and Glob send a search root; a deny or approval glob rule above it can still match files below.
        let search = req.action_kind == ActionKind::FileRead
            && matches!(req.tool_name.as_str(), "Grep" | "Glob");
        if search
            && v.effect != Effect::Deny
            && let Some(hit) = search_root_verdict(&live.contract, &names.0)
            && (hit.effect == Effect::Deny || v.effect == Effect::Allow)
        {
            v = hit;
        }
        // A rule may name a link on the way. An alias only tightens: it never allows, and a missing
        // allow rule for it does not deny.
        for alias in &names.1 {
            let named = ActionRequest {
                normalized_resource: Some(alias.clone()),
                ..action.clone()
            };
            let by_name = Some(evaluate(&named, Some(&live.session), Some(&live.contract)))
                .filter(|a| !unmatched(a));
            let below = search
                .then(|| search_root_verdict(&live.contract, alias))
                .flatten();
            for hit in [by_name, below].into_iter().flatten() {
                if strictness(&hit) > strictness(&v) {
                    v = hit;
                }
            }
        }
        Judged {
            verdict: v,
            block: Block::Rules,
            action: Some((action, names)),
        }
    }

    /// The answer and its `PolicyDecision` for an authenticated request, why it was refused, and the
    /// normalized resource if there is one. The decision holds no resource.
    fn decide(
        &self,
        n: u64,
        req: &HookRequest,
        live: &Live,
    ) -> (HookResponse, PolicyDecision, Block, Option<String>) {
        let decision = |resp: &HookResponse,
                        code: ReasonCode,
                        matched: Vec<String>,
                        contract_id: Option<String>,
                        approval_id: Option<String>| PolicyDecision {
            id: format!("dec_{n:026}"),
            action_id: format!("act_{n:026}"),
            effect: resp.effect,
            reason_code: code,
            reason: resp.reason.clone(),
            matched_rule_ids: matched,
            evaluator_version: EVALUATOR_VERSION.to_owned(),
            contract_id,
            approval_id,
            decided_at: utc_now(),
            provenance: live.session.provenance,
        };
        let judged = self.judge(req, live, format!("act_{n:026}"));
        let mut v = judged.verdict;
        let Some((action, names)) = judged.action else {
            let resp = HookResponse::deny(&v.reason);
            let d = decision(
                &resp,
                v.reason_code,
                v.matched_rule_ids,
                v.contract_id,
                None,
            );
            return (resp, d, judged.block, None);
        };
        // Here and not in `judge`: the safety drill tests the contract alone.
        if v.effect == Effect::Allow && self.held_by_outside_content(req.action_kind, &names.0) {
            v.effect = Effect::RequireApproval;
            v.reason_code = ReasonCode::ApprovalRequired;
        }
        if v.effect == Effect::RequireApproval {
            let unchanged = || {
                self.names(req).is_ok_and(|now| {
                    now == names && !self.writes_agent_settings(req.action_kind, &now)
                })
            };
            let (resp, code, approval_id) =
                self.await_approval(n, &action, &req.tool_name, unchanged);
            let d = decision(&resp, code, v.matched_rule_ids, v.contract_id, approval_id);
            return (resp, d, judged.block, Some(names.0));
        }
        let resp = HookResponse::new(v.effect, &v.reason);
        let d = decision(
            &resp,
            v.reason_code,
            v.matched_rule_ids,
            v.contract_id,
            None,
        );
        (resp, d, judged.block, Some(names.0))
    }

    /// Replaces the session and the token that speaks for it; the contract stays. The old token stops
    /// working at once and the old session's approvals are cancelled. An empty token admits nobody.
    pub fn bind_session(
        &self,
        session: ProtectedSession,
        token: String,
    ) -> Result<(), ErrorEnvelope> {
        {
            let mut live = self.live.write().map_err(|_| internal())?;
            self.cancel_approvals(&live.session.id);
            *live = Arc::new(Live {
                session,
                contract: live.contract.clone(),
                superseded: live.superseded.clone(),
                token,
            });
        }
        self.wake.notify_all();
        Ok(())
    }

    /// A new state of the current session; any other id is refused. Leaving `active` cancels its approvals.
    pub fn update_session(&self, session: ProtectedSession) -> Result<(), ErrorEnvelope> {
        {
            let mut live = self.live.write().map_err(|_| internal())?;
            if live.session.id != session.id {
                return Err(internal());
            }
            if session.state != SessionState::Active {
                self.cancel_approvals(&session.id);
            }
            *live = Arc::new(Live {
                session,
                contract: live.contract.clone(),
                superseded: live.superseded.clone(),
                token: live.token.clone(),
            });
        }
        self.wake.notify_all();
        Ok(())
    }

    // replaced on merge
    pub fn allows_egress(&self, _host: &str, _port: u16) -> bool {
        false
    }
}

fn pending(queue: &ApprovalQueue) -> Vec<&ApprovalRequest> {
    queue.list(&ListApprovalsRequest {
        status: Some(ApprovalStatus::Pending),
        session_id: None,
    })
}

/// Reads one request line, answers once. Parse failure or oversize answers deny.
pub fn serve_one<S: Read + Write>(mut stream: S, authorize: impl Fn(&HookRequest) -> HookResponse) {
    let mut line = Vec::new();
    let read = BufReader::new((&mut stream).take(MAX_MESSAGE_BYTES as u64 + 1))
        .read_until(b'\n', &mut line);
    let resp = match read {
        Ok(_) if line.len() <= MAX_MESSAGE_BYTES && line.ends_with(b"\n") => {
            match serde_json::from_slice::<HookRequest>(&line) {
                Ok(req) => authorize(&req),
                Err(_) => HookResponse::deny("malformed request"),
            }
        }
        _ => HookResponse::deny("malformed request"),
    };
    if let Ok(mut out) = serde_json::to_vec(&resp) {
        out.push(b'\n');
        let _ = stream.write_all(&out).and_then(|()| stream.flush());
    }
}

// Unix only: `Workspace::new` refuses on native Windows (fail closed, see #44).
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use sentinel_types::{
        ContractStatus, DefaultEffect, Effect, EnforcementStatus, Platform, PolicyRule, Provenance,
        SessionState,
    };
    use std::path::PathBuf;
    use std::sync::Arc;

    const TOKEN: &str = "tok";

    /// Canonical temp dir `<tmp>/sentinel-authz-<name>-<pid>/{ws,outside}`.
    fn dirs(name: &str) -> (PathBuf, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("sentinel-authz-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("ws")).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        let base = base.canonicalize().unwrap();
        (base.join("ws"), base.join("outside"))
    }

    fn authorizer(ws: &std::path::Path, token: &str) -> Authorizer {
        authorizer_with(ws, token, &[])
    }

    /// `extra`: `(effect, pattern relative to the workspace)` FileRead rules.
    fn authorizer_with(ws: &std::path::Path, token: &str, extra: &[(Effect, &str)]) -> Authorizer {
        let ws_s = ws.to_str().unwrap();
        let rule = |id: &str, kind, res: String| PolicyRule {
            id: id.into(),
            contract_id: "ctr_1".into(),
            effect: Effect::Allow,
            action_kind: kind,
            resource: res,
            description: None,
            enabled: true,
        };
        let session = ProtectedSession {
            id: "ses_1".into(),
            agent_id: "agt_1".into(),
            contract_id: "ctr_1".into(),
            state: SessionState::Active,
            enforcement_level: EnforcementStatus::Advisory,
            platform: Platform::Macos,
            workspace_root: ws_s.into(),
            started_at: None,
            stopped_at: None,
            error: None,
            provenance: Provenance::Simulated,
        };
        let contract = SecurityContract {
            id: "ctr_1".into(),
            agent_id: "agt_1".into(),
            name: "t".into(),
            status: ContractStatus::Active,
            default_effect: DefaultEffect::Deny,
            intent: None,
            proposal_source: None,
            rules: vec![
                rule("rul_1", ActionKind::FileRead, format!("{ws_s}/**")),
                rule("rul_2", ActionKind::ShellExec, "git".into()),
                rule("rul_3", ActionKind::McpCall, "files/*".into()),
            ]
            .into_iter()
            .chain(
                extra
                    .iter()
                    .enumerate()
                    .map(|(i, (effect, pat))| PolicyRule {
                        effect: *effect,
                        ..rule(
                            &format!("rul_x{i}"),
                            ActionKind::FileRead,
                            format!("{ws_s}{pat}"),
                        )
                    }),
            )
            .collect(),
            approved_at: None,
            provenance: Provenance::Simulated,
            created_at: "2026-12-20T00:00:00Z".into(),
            updated_at: "2026-12-20T00:00:00Z".into(),
        };
        Authorizer::new(session, contract, token.into(), Workspace::new(ws).unwrap())
    }

    #[test]
    fn egress_follows_the_contract_and_stops_with_the_session() {
        let (ws, _) = dirs("egress");
        let base = authorizer(&ws, TOKEN);
        let mut contract = base.contract().unwrap();
        let rule = contract.rules[0].clone();
        for (effect, host) in [
            (Effect::Allow, "example.com:443"),
            (Effect::RequireApproval, "ask.example.com:443"),
            (Effect::Deny, "no.example.com:443"),
        ] {
            contract.rules.push(PolicyRule {
                id: format!("rul_{host}"),
                effect,
                action_kind: ActionKind::NetworkConnect,
                resource: host.into(),
                ..rule.clone()
            });
        }
        let a = Authorizer::new(
            base.session().unwrap(),
            contract,
            TOKEN.into(),
            Workspace::new(&ws).unwrap(),
        );
        for (host, port, want) in [
            ("example.com", 443, true),
            ("ask.example.com", 443, true),
            ("api.anthropic.com", 443, true),
            ("platform.claude.com", 443, true),
            ("api.anthropic.com", 80, false),
            ("evil.api.anthropic.com", 443, false),
            ("example.com", 80, false),
            ("no.example.com", 443, false),
            ("other.example.com", 443, false),
            ("", 443, false),
            ("example.com:443", 443, false),
            ("user@example.com", 443, false),
            ("::1", 443, false),
        ] {
            assert_eq!(a.allows_egress(host, port), want, "{host}:{port}");
        }
        a.revoke(None).unwrap();
        assert!(!a.allows_egress("example.com", 443));
        assert!(!a.allows_egress("api.anthropic.com", 443));
    }

    /// Threat T27: a contract that allows every write in the workspace still cannot let the agent edit the
    /// settings that register the hook, by any spelling or through a symlink.
    #[cfg(unix)]
    #[test]
    fn agent_settings_cannot_be_written_even_when_the_contract_allows_it() {
        // The workspace itself sits below a `.claude` directory: only the part below the root counts.
        let (base, _) = dirs("settings");
        let ws = base.join(".claude/ws");
        std::fs::create_dir_all(ws.join("sub")).unwrap();
        std::fs::create_dir_all(ws.join("real")).unwrap();
        let old = authorizer(&ws, TOKEN);
        let mut contract = old.contract().unwrap();
        contract.rules[0].action_kind = ActionKind::FileWrite;
        let a = Authorizer::new(
            old.session().unwrap(),
            contract,
            TOKEN.into(),
            Workspace::new(&ws).unwrap(),
        );
        let write = |p: &str| {
            a.authorize(&req(
                ActionKind::FileWrite,
                &format!("{}/{p}", ws.display()),
            ))
        };
        for p in [
            ".claude/settings.json",
            ".claude/settings.local.json",
            ".CLAUDE/Settings.json",
            "sub/../.claude/settings.json",
            "sub/.claude/settings.json",
            ".claude/hooks/x.sh",
        ] {
            let r = write(p);
            assert_eq!(r.effect, Effect::Deny, "{p}");
            assert_eq!(r.reason, "Agent settings are protected.", "{p}");
        }
        for p in ["ok.txt", "claude/x", ".claude.md", "real/settings.json"] {
            assert_eq!(write(p).effect, Effect::Allow, "{p}");
        }
        std::os::unix::fs::symlink(ws.join("real"), ws.join(".claude")).unwrap();
        for p in [".claude/settings.json", "real/settings.json"] {
            assert_eq!(write(p).effect, Effect::Deny, "linked {p}");
        }
    }

    fn req(kind: ActionKind, raw: &str) -> HookRequest {
        HookRequest {
            version: PROTOCOL_VERSION,
            session_token: TOKEN.into(),
            tool_name: "t".into(),
            action_kind: kind,
            raw_resource: raw.into(),
            cwd: "/".into(),
            tool_use_id: "tu".into(),
        }
    }

    fn tool(a: &Authorizer, tool: &str, raw: &str) -> Effect {
        let r = HookRequest {
            tool_name: tool.into(),
            ..req(ActionKind::FileRead, raw)
        };
        a.authorize(&r).effect
    }

    fn effect(a: &Authorizer, kind: ActionKind, raw: &str) -> Effect {
        a.authorize(&req(kind, raw)).effect
    }

    #[test]
    fn version_and_token_gates() {
        let (ws, _) = dirs("gates");
        let f = format!("{}/a.txt", ws.display());
        let a = authorizer(&ws, TOKEN);
        assert_eq!(effect(&a, ActionKind::FileRead, &f), Effect::Allow);
        let bad_version = HookRequest {
            version: 9,
            ..req(ActionKind::FileRead, &f)
        };
        assert_eq!(a.authorize(&bad_version).effect, Effect::Deny);
        let wrong = HookRequest {
            session_token: "nope".into(),
            ..req(ActionKind::FileRead, &f)
        };
        assert_eq!(a.authorize(&wrong).effect, Effect::Deny);
        let empty = authorizer(&ws, "");
        let blank = HookRequest {
            session_token: String::new(),
            ..req(ActionKind::FileRead, &f)
        };
        assert_eq!(empty.authorize(&blank).effect, Effect::Deny);
    }

    #[test]
    fn dotdot_escape_denied() {
        let (ws, _) = dirs("dotdot");
        let a = authorizer(&ws, TOKEN);
        let p = format!("{}/../outside/x", ws.display());
        assert_eq!(effect(&a, ActionKind::FileRead, &p), Effect::Deny);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_denied() {
        let (ws, outside) = dirs("symlink");
        std::fs::write(outside.join("secret"), "s").unwrap();
        std::os::unix::fs::symlink(&outside, ws.join("link")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), ws.join("flink")).unwrap();
        let a = authorizer(&ws, TOKEN);
        for p in ["link/secret", "flink", "link/new"] {
            let p = format!("{}/{p}", ws.display());
            assert_eq!(effect(&a, ActionKind::FileRead, &p), Effect::Deny, "{p}");
        }
    }

    #[test]
    fn shell_program_must_be_a_bare_name() {
        let (ws, _) = dirs("shell");
        let a = authorizer(&ws, TOKEN);
        for raw in [
            "/ws/tmp/ls x",
            "./ls",
            "'/tmp/d/ls p'/evil x",
            "\"ls\" x",
            "ls\u{00a0}x",
            " ls",
            "A=1 ls",
            "git status && curl x",
        ] {
            assert_eq!(
                effect(&a, ActionKind::ShellExec, raw),
                Effect::Deny,
                "{raw:?}"
            );
        }
        assert_eq!(
            effect(&a, ActionKind::ShellExec, "git status"),
            Effect::Allow
        );
    }

    #[test]
    fn mcp_call_matches_rule_and_secret_delete_denied() {
        let (ws, _) = dirs("mcp");
        let a = authorizer(&ws, TOKEN);
        assert_eq!(effect(&a, ActionKind::McpCall, "files/read"), Effect::Allow);
        assert_eq!(effect(&a, ActionKind::McpCall, "other/read"), Effect::Deny);
        assert_eq!(effect(&a, ActionKind::SecretAccess, "x"), Effect::Deny);
        let f = format!("{}/a", ws.display());
        assert_eq!(effect(&a, ActionKind::FileDelete, &f), Effect::Deny);
    }

    #[test]
    fn search_root_above_glob_rule_is_denied_or_gated() {
        let (ws, _) = dirs("search");
        std::fs::create_dir_all(ws.join("src")).unwrap();
        std::fs::create_dir_all(ws.join("other")).unwrap();
        std::fs::write(ws.join("src/main.rs"), "x").unwrap();
        std::fs::write(ws.join("src/.env"), "x").unwrap();
        let w = ws.display();
        let a = authorizer_with(
            &ws,
            TOKEN,
            &[
                (Effect::Deny, "/**/.env"),
                (Effect::RequireApproval, "/**/*.pem"),
            ],
        );
        for t in ["Grep", "Glob"] {
            assert_eq!(tool(&a, t, &format!("{w}/src")), Effect::Deny, "{t}");
        }
        assert_eq!(tool(&a, "Read", &format!("{w}/src/main.rs")), Effect::Allow);
        assert_eq!(tool(&a, "Read", &format!("{w}/src")), Effect::Allow);
        assert_eq!(tool(&a, "Read", &format!("{w}/src/.env")), Effect::Deny);
        // Only an approval rule: gated for search tools, free for plain reads.
        // The approval wait now blocks, so use a 1 s window: gated means it opened an approval and expired.
        let b = authorizer_with(&ws, TOKEN, &[(Effect::RequireApproval, "/**/*.pem")])
            .with_approval_window(1);
        let gated = HookRequest {
            tool_name: "Grep".into(),
            ..req(ActionKind::FileRead, &format!("{w}/src"))
        };
        let r = b.authorize(&gated);
        assert_eq!(
            (r.effect, r.reason.as_str()),
            (Effect::Deny, "Approval expired.")
        );
        assert_eq!(b.approvals.lock().unwrap().list(&all()).len(), 1);
        assert_eq!(tool(&b, "Read", &format!("{w}/src/main.rs")), Effect::Allow);
        // A rule that cannot reach below the root does not hit.
        let c = authorizer_with(&ws, TOKEN, &[(Effect::Deny, "/src/.env")]);
        assert_eq!(tool(&c, "Grep", &format!("{w}/other")), Effect::Allow);
        assert_eq!(tool(&c, "Grep", &format!("{w}/src")), Effect::Deny);
    }

    fn all() -> ListApprovalsRequest {
        ListApprovalsRequest {
            status: None,
            session_id: None,
        }
    }

    /// An authorizer where `*.pem` reads need approval, with the given window.
    fn gated(name: &str, window: u32) -> (Arc<Authorizer>, String) {
        let (ws, _) = dirs(name);
        let a = authorizer_with(&ws, TOKEN, &[(Effect::RequireApproval, "/**/*.pem")])
            .with_approval_window(window);
        (Arc::new(a), format!("{}/k.pem", ws.display()))
    }

    fn spawn_req(a: &Arc<Authorizer>, path: &str) -> std::thread::JoinHandle<HookResponse> {
        let (a, path) = (Arc::clone(a), path.to_owned());
        std::thread::spawn(move || a.authorize(&req(ActionKind::FileRead, &path)))
    }

    /// Waits for a pending approval that is not in `known`.
    fn wait_pending(a: &Authorizer, known: &[String]) -> ApprovalRequest {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(p) = a
                .pending_approvals()
                .into_iter()
                .find(|p| !known.contains(&p.id))
            {
                return p;
            }
            assert!(Instant::now() < deadline, "no pending approval appeared");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn approve_from_another_thread_allows() {
        let (a, path) = gated("approve", 30);
        let h = spawn_req(&a, &path);
        let p = wait_pending(&a, &[]);
        assert_eq!(p.status, ApprovalStatus::Pending);
        a.resolve_approval(&p.id, true).unwrap();
        let r = h.join().unwrap();
        assert_eq!(r.effect, Effect::Allow, "{}", r.reason);
    }

    #[test]
    fn deny_from_another_thread_denies() {
        let (a, path) = gated("denyres", 30);
        let h = spawn_req(&a, &path);
        let p = wait_pending(&a, &[]);
        a.resolve_approval(&p.id, false).unwrap();
        let r = h.join().unwrap();
        assert_eq!(
            (r.effect, r.reason.as_str()),
            (Effect::Deny, "Approval was denied.")
        );
    }

    #[test]
    fn no_decision_expires_to_deny_and_late_resolution_is_rejected() {
        let (a, path) = gated("expire", 1);
        let t = Instant::now();
        let r = a.authorize(&req(ActionKind::FileRead, &path));
        assert_eq!(
            (r.effect, r.reason.as_str()),
            (Effect::Deny, "Approval expired.")
        );
        assert!(t.elapsed() < Duration::from_secs(5));
        assert!(a.pending_approvals().is_empty());
        let id = a.approvals.lock().unwrap().list(&all())[0].id.clone();
        assert_eq!(a.resolve_approval(&id, true), Err(ApprovalError::Expired));
        assert_eq!(
            a.resolve_approval("apr_nope", true),
            Err(ApprovalError::NotFound)
        );
    }

    #[test]
    fn approval_is_single_use_and_a_repeat_opens_a_new_one() {
        let (a, path) = gated("single", 30);
        let h = spawn_req(&a, &path);
        let first = wait_pending(&a, &[]);
        a.resolve_approval(&first.id, true).unwrap();
        assert_eq!(h.join().unwrap().effect, Effect::Allow);
        assert_eq!(
            a.resolve_approval(&first.id, true),
            Err(ApprovalError::NotPending)
        );
        // The identical call must wait for its own decision, not ride on the used approval.
        let h2 = spawn_req(&a, &path);
        let second = wait_pending(&a, std::slice::from_ref(&first.id));
        assert_ne!(second.id, first.id);
        assert_ne!(second.action_id, first.action_id);
        a.resolve_approval(&second.id, false).unwrap();
        assert_eq!(h2.join().unwrap().effect, Effect::Deny);
    }

    #[test]
    fn allow_and_deny_rules_never_open_an_approval() {
        let (ws, _) = dirs("noopen");
        let a = authorizer_with(&ws, TOKEN, &[(Effect::Deny, "/**/*.pem")]);
        let w = ws.display();
        assert_eq!(
            effect(&a, ActionKind::FileRead, &format!("{w}/a.txt")),
            Effect::Allow
        );
        assert_eq!(
            effect(&a, ActionKind::FileRead, &format!("{w}/k.pem")),
            Effect::Deny
        );
        assert_eq!(
            effect(&a, ActionKind::ShellExec, "git status"),
            Effect::Allow
        );
        assert!(a.approvals.lock().unwrap().list(&all()).is_empty());
    }

    /// A rule that names a link holds, and an alias only ever tightens.
    #[cfg(unix)]
    #[test]
    fn a_rule_on_a_link_name_applies() {
        use std::os::unix::fs::symlink;
        let (ws, _) = dirs("alias");
        std::fs::create_dir_all(ws.join("x")).unwrap();
        std::fs::create_dir_all(ws.join("sub")).unwrap();
        std::fs::write(ws.join("x/dev.env"), "x").unwrap();
        symlink("x/dev.env", ws.join(".env")).unwrap();
        symlink("x/dev.env", ws.join("ask")).unwrap();
        symlink("x", ws.join("private")).unwrap();
        symlink("private", ws.join("chain")).unwrap();
        symlink("x", ws.join("ok")).unwrap();
        symlink("x", ws.join("é")).unwrap();
        symlink("loop", ws.join("loop")).unwrap();
        let (a, _) = recorded(authorizer_with(
            &ws,
            TOKEN,
            &[
                (Effect::Deny, "/.env"),
                (Effect::Deny, "/private/**"),
                (Effect::RequireApproval, "/ask"),
            ],
        ));
        let a = a.with_approval_window(1);
        let seen = Arc::new(Mutex::new(Vec::<PolicyDecision>::new()));
        let s2 = Arc::clone(&seen);
        let a = a.with_decision_observer(move |_, d| {
            s2.lock().unwrap().push(d.clone());
            Ok(())
        });
        let w = ws.display();
        let read = |p: &str| effect(&a, ActionKind::FileRead, &format!("{w}/{p}"));
        for p in ["x/dev.env", "ok/dev.env"] {
            assert_eq!(read(p), Effect::Allow, "{p}");
        }
        for p in [".env", "private/dev.env", "private/new", "chain/dev.env"] {
            assert_eq!(read(p), Effect::Deny, "{p}");
            let d = seen.lock().unwrap().pop().unwrap();
            assert_eq!(d.reason_code, ReasonCode::ExplicitDeny, "{p}");
            assert!(d.matched_rule_ids[0].starts_with("rul_x"), "{p}");
        }
        // Unreadable or unfollowable names deny.
        for p in ["é/dev.env", "loop"] {
            assert_eq!(read(p), Effect::Deny, "{p}");
        }
        assert_eq!(read("ask"), Effect::Deny, "nobody answers");
        let d = seen.lock().unwrap().pop().unwrap();
        assert_eq!(d.reason_code, ReasonCode::ApprovalExpired);
        assert_eq!(d.matched_rule_ids, ["rul_x2"]);
        for p in ["private", "chain"] {
            assert_eq!(tool(&a, "Grep", &format!("{w}/{p}")), Effect::Deny, "{p}");
        }
        assert_eq!(tool(&a, "Glob", &format!("{w}/ok")), Effect::Allow);
    }

    /// A glob rule below a linked search root, and an allow that covers only the target.
    #[cfg(unix)]
    #[test]
    fn an_alias_never_needs_an_allow_rule() {
        let (ws, _) = dirs("aliasallow");
        std::fs::create_dir_all(ws.join("x")).unwrap();
        std::os::unix::fs::symlink("x", ws.join("l")).unwrap();
        let base = authorizer_with(&ws, TOKEN, &[(Effect::Deny, "/l/**/*.pem")]);
        let mut contract = base.contract().unwrap();
        contract.rules[0].resource = format!("{}/x/**", ws.display());
        let a = Authorizer::new(
            base.session().unwrap(),
            contract,
            TOKEN.into(),
            Workspace::new(&ws).unwrap(),
        );
        let w = ws.display();
        assert_eq!(
            effect(&a, ActionKind::FileRead, &format!("{w}/l/a.txt")),
            Effect::Allow
        );
        assert_eq!(
            effect(&a, ActionKind::FileRead, &format!("{w}/l/k.pem")),
            Effect::Deny
        );
        assert_eq!(tool(&a, "Grep", &format!("{w}/x")), Effect::Allow);
        assert_eq!(tool(&a, "Grep", &format!("{w}/l")), Effect::Deny);
    }

    /// The `.claude` protection sees link names too.
    #[cfg(unix)]
    #[test]
    fn agent_settings_reached_by_a_link_named_claude_are_protected() {
        let (ws, _) = dirs("aliasclaude");
        std::fs::create_dir_all(ws.join("sub")).unwrap();
        std::fs::create_dir_all(ws.join("plain")).unwrap();
        std::os::unix::fs::symlink(ws.join("plain"), ws.join("sub/.claude")).unwrap();
        let a = authorizer(&ws, TOKEN);
        let p = format!("{}/sub/.claude/settings.json", ws.display());
        let r = a.authorize(&req(ActionKind::FileWrite, &p));
        assert_eq!(
            (r.effect, r.reason.as_str()),
            (Effect::Deny, "Agent settings are protected.")
        );
    }

    /// What is approved must still be what runs.
    #[cfg(unix)]
    #[test]
    fn a_path_changed_during_the_wait_is_not_allowed() {
        use std::os::unix::fs::symlink;
        // (name, what happens to `out/s.json` or the workspace while the human decides)
        type Change = fn(&std::path::Path);
        let cases: [(&str, Change); 3] = [
            ("target", |ws| {
                std::fs::remove_dir(ws.join("out")).unwrap();
                symlink(ws.join("other"), ws.join("out")).unwrap();
            }),
            ("loop", |ws| {
                std::fs::remove_dir(ws.join("out")).unwrap();
                symlink(ws.join("out"), ws.join("out")).unwrap();
            }),
            // Same names, but `.claude` now links to where they are.
            ("settings", |ws| {
                symlink(ws.join("out"), ws.join(".claude")).unwrap()
            }),
        ];
        for (name, change) in cases {
            let (ws, _) = dirs(&format!("swap-{name}"));
            std::fs::create_dir_all(ws.join("out")).unwrap();
            std::fs::create_dir_all(ws.join("other")).unwrap();
            let base = authorizer_with(&ws, TOKEN, &[(Effect::RequireApproval, "/out/**")]);
            let mut contract = base.contract().unwrap();
            for r in &mut contract.rules {
                if r.action_kind == ActionKind::FileRead {
                    r.action_kind = ActionKind::FileWrite;
                }
            }
            let (a, codes) = recorded(Authorizer::new(
                base.session().unwrap(),
                contract,
                TOKEN.into(),
                Workspace::new(&ws).unwrap(),
            ));
            let notices = Notices::default();
            let n2 = Arc::clone(&notices);
            let a = Arc::new(a.with_approval_notice_observer(move |n| {
                n2.lock().unwrap().push((n.approval_id.clone(), n.status));
            }));
            let path = format!("{}/out/s.json", ws.display());
            let write = || {
                let (a, path) = (Arc::clone(&a), path.clone());
                std::thread::spawn(move || a.authorize(&req(ActionKind::FileWrite, &path)))
            };
            // Control: unchanged, it is allowed.
            let h = write();
            let first = wait_pending(&a, &[]);
            a.resolve_approval(&first.id, true).unwrap();
            assert_eq!(h.join().unwrap().effect, Effect::Allow, "{name}");

            let h = write();
            let p = wait_pending(&a, std::slice::from_ref(&first.id));
            change(&ws);
            a.resolve_approval(&p.id, true).unwrap();
            let r = h.join().unwrap();
            assert_eq!(
                (r.effect, r.reason.as_str()),
                (Effect::Deny, "The path changed while waiting for approval."),
                "{name}"
            );
            assert_eq!(
                codes.lock().unwrap().last(),
                Some(&ReasonCode::EvaluatorError)
            );
            assert_eq!(
                notices.lock().unwrap().last(),
                Some(&(p.id.clone(), ApprovalStatus::Expired))
            );
            let stored = a.list_approvals(&all());
            let stored = stored.iter().find(|x| x.id == p.id).unwrap();
            assert_eq!(stored.status, ApprovalStatus::Expired);
        }
    }

    #[test]
    fn poisoned_approval_state_denies() {
        let (a, path) = gated("poison", 5);
        let b = Arc::clone(&a);
        let _ = std::thread::spawn(move || {
            let _guard = b.approvals.lock().unwrap();
            panic!("poison the lock");
        })
        .join();
        let r = a.authorize(&req(ActionKind::FileRead, &path));
        assert_eq!(r.effect, Effect::Deny);
        assert!(a.resolve_approval("apr_x", true).is_err());
        assert!(a.pending_approvals().is_empty());
    }

    type Seen = Arc<Mutex<Vec<PolicyDecision>>>;
    type Notices = Arc<Mutex<Vec<(String, ApprovalStatus)>>>;
    type Rejected = Arc<Mutex<Vec<Rejection>>>;
    type Observed = (Arc<Authorizer>, String, Seen, Notices, Rejected);

    /// Wraps a gated authorizer with all three observers.
    fn observed(name: &str, window: u32) -> Observed {
        let (ws, _) = dirs(name);
        let (seen, notices, rejected): (Seen, Notices, Rejected) = Default::default();
        let (s2, n2, r2) = (seen.clone(), notices.clone(), Arc::clone(&rejected));
        let a = authorizer_with(&ws, TOKEN, &[(Effect::RequireApproval, "/**/*.pem")])
            .with_approval_window(window)
            .with_decision_observer(move |_, d| {
                s2.lock().unwrap().push(d.clone());
                Ok(())
            })
            .with_approval_notice_observer(move |n| {
                n2.lock().unwrap().push((n.approval_id.clone(), n.status));
            })
            .with_rejection_observer(move |r| r2.lock().unwrap().push(r));
        (
            Arc::new(a),
            format!("{}/k.pem", ws.display()),
            seen,
            notices,
            rejected,
        )
    }

    #[test]
    fn decision_observer_fires_once_per_authenticated_request_without_the_resource() {
        let (a, pem, seen, _, rejected) = observed("obs-once", 5);
        let ws = std::path::Path::new(&pem)
            .parent()
            .unwrap()
            .display()
            .to_string();
        let secret = format!("{ws}/SECRET-sk-live-123.txt");
        assert_eq!(effect(&a, ActionKind::FileRead, &secret), Effect::Allow);
        assert_eq!(
            effect(&a, ActionKind::ShellExec, "rm -rf SECRET-sk-live-123"),
            Effect::Deny
        );
        // Normalize failure still reports a deny decision.
        assert_eq!(
            effect(&a, ActionKind::SecretAccess, "SECRET-sk-live-123"),
            Effect::Deny
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert_eq!(
            seen.iter().map(|d| d.effect).collect::<Vec<_>>(),
            [Effect::Allow, Effect::Deny, Effect::Deny]
        );
        assert_eq!(seen[2].reason_code, ReasonCode::EvaluatorError);
        for d in seen.iter() {
            assert!(d.id.starts_with("dec_") && d.action_id.starts_with("act_"));
            assert_eq!(d.provenance, Provenance::Simulated);
            assert!(d.approval_id.is_none());
            assert!(!serde_json::to_string(d).unwrap().contains("SECRET"));
        }
        assert_ne!(seen[0].id, seen[1].id);
        assert!(rejected.lock().unwrap().is_empty());
    }

    #[test]
    fn rejections_are_reported_but_are_not_decisions() {
        let (a, pem, seen, _, rejected) = observed("obs-rej", 5);
        let bad_version = HookRequest {
            version: 9,
            ..req(ActionKind::FileRead, &pem)
        };
        let bad_token = HookRequest {
            session_token: "nope".into(),
            ..req(ActionKind::FileRead, &pem)
        };
        assert_eq!(a.authorize(&bad_version).effect, Effect::Deny);
        assert_eq!(a.authorize(&bad_token).effect, Effect::Deny);
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(
            *rejected.lock().unwrap(),
            [Rejection::UnsupportedVersion, Rejection::InvalidToken]
        );
    }

    #[test]
    fn approval_outcomes_give_one_final_decision_and_open_end_notices() {
        for (name, approve, effect, code, status) in [
            (
                "obs-yes",
                Some(true),
                Effect::Allow,
                ReasonCode::ApprovalRequired,
                ApprovalStatus::Approved,
            ),
            (
                "obs-no",
                Some(false),
                Effect::Deny,
                ReasonCode::ApprovalDenied,
                ApprovalStatus::Denied,
            ),
            (
                "obs-exp",
                None,
                Effect::Deny,
                ReasonCode::ApprovalExpired,
                ApprovalStatus::Expired,
            ),
        ] {
            let (a, pem, seen, notices, _) = observed(name, if approve.is_some() { 30 } else { 1 });
            let h = spawn_req(&a, &pem);
            if let Some(yes) = approve {
                a.resolve_approval(&wait_pending(&a, &[]).id, yes).unwrap();
            }
            assert_eq!(h.join().unwrap().effect, effect, "{name}");
            // Read afterwards: expiry has whole-second resolution, so a 1 s window can close before a poll sees it.
            let approvals = a.list_approvals(&all());
            assert_eq!(approvals.len(), 1, "{name}");
            let p = &approvals[0];
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 1, "{name}");
            assert_eq!(
                (seen[0].effect, seen[0].reason_code),
                (effect, code),
                "{name}"
            );
            assert_eq!(seen[0].approval_id.as_deref(), Some(p.id.as_str()));
            assert_eq!(seen[0].matched_rule_ids.len(), 1);
            assert_eq!(
                *notices.lock().unwrap(),
                [
                    (p.id.clone(), ApprovalStatus::Pending),
                    (p.id.clone(), status)
                ],
                "{name}"
            );
        }
    }

    #[test]
    fn ids_do_not_restart_at_zero() {
        let (ws, _) = dirs("ids");
        let (a, b) = (authorizer(&ws, TOKEN), authorizer(&ws, TOKEN));
        assert!(a.counter.load(Ordering::Relaxed) > 1 << 40);
        assert!(b.counter.load(Ordering::Relaxed) >= a.counter.load(Ordering::Relaxed));
    }

    #[test]
    fn a_decision_that_cannot_be_recorded_never_allows() {
        let (ws, _) = dirs("recorder-fails");
        let calls = Arc::new(Mutex::new(0u32));
        let c2 = Arc::clone(&calls);
        let a = authorizer(&ws, TOKEN).with_decision_observer(move |_, _| {
            *c2.lock().unwrap() += 1;
            Err(())
        });
        let f = format!("{}/a.txt", ws.display());
        let r = a.authorize(&req(ActionKind::FileRead, &f));
        assert_eq!(
            (r.effect, r.reason.as_str()),
            (Effect::Deny, "audit log unavailable")
        );
        // A deny stays a deny, with its own reason.
        let r = a.authorize(&req(ActionKind::ShellExec, "rm"));
        assert_eq!(r.effect, Effect::Deny);
        assert_ne!(r.reason, "audit log unavailable");
        assert_eq!(*calls.lock().unwrap(), 2);
    }

    /// An authorizer that also keeps every final decision's reason code.
    fn recorded(a: Authorizer) -> (Authorizer, Arc<Mutex<Vec<ReasonCode>>>) {
        let codes = Arc::new(Mutex::new(Vec::new()));
        let c2 = Arc::clone(&codes);
        let a = a.with_decision_observer(move |_, d| {
            c2.lock().unwrap().push(d.reason_code);
            Ok(())
        });
        (a, codes)
    }

    #[test]
    fn sec08_revoked_rule_denies_the_next_request_with_reason_revoked() {
        let (ws, _) = dirs("revoke-rule");
        let (a, codes) = recorded(authorizer(&ws, TOKEN));
        let f = format!("{}/a.txt", ws.display());
        assert_eq!(effect(&a, ActionKind::FileRead, &f), Effect::Allow);
        let out = a.revoke(Some(&["rul_1".to_owned()])).unwrap();
        assert_eq!(out.revoked_rule_ids, ["rul_1"]);
        assert_eq!(effect(&a, ActionKind::FileRead, &f), Effect::Deny);
        assert_eq!(
            *codes.lock().unwrap(),
            [ReasonCode::ExplicitAllow, ReasonCode::Revoked]
        );
        // Other rules and the session are untouched.
        assert_eq!(effect(&a, ActionKind::ShellExec, "git"), Effect::Allow);
        assert_eq!(a.session().unwrap().state, SessionState::Active);
        assert_eq!(a.contract().unwrap().status, ContractStatus::Active);
    }

    #[test]
    fn a_revoke_error_changes_nothing() {
        let (ws, _) = dirs("revoke-err");
        let a = authorizer_with(&ws, TOKEN, &[(Effect::Deny, "/**/*.pem")]);
        let before = a.contract().unwrap();
        for bad in [
            vec!["rul_x0".to_owned()],
            vec!["rul_nope".to_owned()],
            vec!["rul_1".to_owned(), "rul_nope".to_owned()],
            Vec::new(),
        ] {
            assert!(a.revoke(Some(&bad)).is_err());
        }
        assert_eq!(a.contract().unwrap(), before);
        let f = format!("{}/a.txt", ws.display());
        assert_eq!(effect(&a, ActionKind::FileRead, &f), Effect::Allow);
        assert_eq!(
            effect(&a, ActionKind::FileRead, &format!("{f}.pem")),
            Effect::Deny
        );
        // A whole revoke twice: the second is a conflict and leaves the revoked state.
        a.revoke(None).unwrap();
        let revoked = a.contract().unwrap();
        assert_eq!(a.revoke(None).unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(a.contract().unwrap(), revoked);
    }

    #[test]
    fn whole_revoke_stops_the_session_and_denies_everything() {
        let (ws, _) = dirs("revoke-all");
        let (a, codes) = recorded(authorizer(&ws, TOKEN));
        let f = format!("{}/a.txt", ws.display());
        a.revoke(None).unwrap();
        assert_eq!(a.session().unwrap().state, SessionState::Stopping);
        assert_eq!(a.contract().unwrap().status, ContractStatus::Revoked);
        for (kind, raw) in [
            (ActionKind::FileRead, f.as_str()),
            (ActionKind::ShellExec, "git"),
            (ActionKind::McpCall, "files/read"),
        ] {
            assert_eq!(effect(&a, kind, raw), Effect::Deny);
        }
        assert!(
            codes
                .lock()
                .unwrap()
                .iter()
                .all(|c| *c == ReasonCode::SessionNotActive)
        );
    }

    #[test]
    fn whole_revoke_denies_a_waiting_approval_at_once() {
        let (a, path) = gated("revoke-wait", 30);
        let h = spawn_req(&a, &path);
        let p = wait_pending(&a, &[]);
        let t = Instant::now();
        a.revoke(None).unwrap();
        let r = h.join().unwrap();
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        assert_eq!(
            (r.effect, r.reason.as_str()),
            (Effect::Deny, "The contract was revoked.")
        );
        assert!(a.pending_approvals().is_empty());
        // The approval can no longer be used.
        assert!(a.resolve_approval(&p.id, true).is_err());
    }

    #[test]
    fn a_partial_revoke_leaves_a_waiting_approval_alone() {
        let (a, path) = gated("revoke-part", 30);
        let h = spawn_req(&a, &path);
        let p = wait_pending(&a, &[]);
        a.revoke(Some(&["rul_2".to_owned()])).unwrap();
        a.resolve_approval(&p.id, true).unwrap();
        assert_eq!(h.join().unwrap().effect, Effect::Allow);
    }

    /// A request judged before a revoke or replace reaches the approval gate after it: no approval may
    /// open, so nothing can be approved for it.
    #[test]
    fn a_request_from_an_old_snapshot_opens_no_approval() {
        for (name, replace, code) in [
            ("late-replace", true, ReasonCode::NoApprovedContract),
            ("late-revoke", false, ReasonCode::Revoked),
        ] {
            let (a, path) = gated(name, 1);
            let old = a.session().unwrap();
            let action = ActionRequest {
                id: "act_late".into(),
                session_id: old.id.clone(),
                agent_id: old.agent_id.clone(),
                action_kind: ActionKind::FileRead,
                resource: path.clone(),
                normalized_resource: Some(path),
                source: ActionSource::ClaudeCodeHook,
                payload_summary: None,
                requested_at: utc_now(),
                provenance: old.provenance,
            };
            if replace {
                let session = ProtectedSession {
                    id: "ses_2".into(),
                    ..old
                };
                a.replace_contract(a.contract().unwrap(), session).unwrap();
            } else {
                a.revoke(None).unwrap();
            }
            let (resp, got, approval) = a.await_approval(1, &action, "Read", || true);
            assert_eq!((resp.effect, got, approval), (Effect::Deny, code, None));
            assert!(a.approvals.lock().unwrap().list(&all()).is_empty());
        }
    }

    #[test]
    fn superseded_contracts_are_capped_and_a_revoked_one_stays_revoked() {
        let (ws, _) = dirs("superseded");
        let a = authorizer(&ws, TOKEN);
        a.revoke(None).unwrap();
        for i in 0..SUPERSEDED_LIMIT + 2 {
            let contract = SecurityContract {
                id: format!("ctr_new{i}"),
                status: ContractStatus::Active,
                ..a.contract().unwrap()
            };
            a.replace_contract(contract, a.session().unwrap()).unwrap();
            let kept = a.contracts().unwrap();
            assert_eq!(kept.len(), (i + 2).min(SUPERSEDED_LIMIT + 1));
            if i == 0 {
                assert_eq!(kept[1].status, ContractStatus::Revoked);
            } else {
                assert_eq!(kept[1].status, ContractStatus::Superseded);
            }
        }
    }

    /// `authorizer_with` plus rules of any kind.
    fn with_rules(ws: &std::path::Path, extra: &[(Effect, ActionKind, &str)]) -> Authorizer {
        let base = authorizer(ws, TOKEN);
        let mut contract = base.contract().unwrap();
        for (i, (effect, kind, resource)) in extra.iter().enumerate() {
            contract.rules.push(PolicyRule {
                id: format!("rul_y{i}"),
                effect: *effect,
                action_kind: *kind,
                resource: (*resource).into(),
                ..contract.rules[0].clone()
            });
        }
        Authorizer::new(
            base.session().unwrap(),
            contract,
            TOKEN.into(),
            Workspace::new(ws).unwrap(),
        )
    }

    /// Sends the request, expects it to wait for approval, then decides it.
    fn asks(a: &Arc<Authorizer>, kind: ActionKind, raw: &str, approve: bool) -> Effect {
        let known: Vec<String> = a.list_approvals(&all()).into_iter().map(|p| p.id).collect();
        let (b, raw) = (Arc::clone(a), raw.to_owned());
        let h = std::thread::spawn(move || b.authorize(&req(kind, &raw)));
        let p = wait_pending(a, &known);
        a.resolve_approval(&p.id, approve).unwrap();
        h.join().unwrap().effect
    }

    const NET: ActionKind = ActionKind::NetworkConnect;
    const MCP: ActionKind = ActionKind::McpCall;
    const SH: ActionKind = ActionKind::ShellExec;

    #[test]
    fn outside_content_lock_gates_commands_and_new_sites_until_cleared() {
        let (ws, _) = dirs("lock");
        let turned_on = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&turned_on);
        let a = Arc::new(
            with_rules(
                &ws,
                &[
                    (Effect::Allow, NET, "a.test:443"),
                    (Effect::Allow, NET, "b.test:443"),
                    (Effect::RequireApproval, NET, "ask.test:443"),
                    (Effect::Deny, SH, "rm"),
                    (Effect::Allow, ActionKind::FileWrite, "/**"),
                ],
            )
            .with_outside_content_observer(move |s| seen.lock().unwrap().push(s.to_owned())),
        );
        let file = format!("{}/a.txt", ws.display());
        let approvals = || a.list_approvals(&all()).len();

        // A denied fetch and a denied approval bring nothing in.
        assert_eq!(effect(&a, NET, "no.test:443"), Effect::Deny);
        assert_eq!(asks(&a, NET, "ask.test:443", false), Effect::Deny);
        assert!(!a.outside_content_lock().locked);
        assert_eq!(effect(&a, SH, "git status"), Effect::Allow);

        assert_eq!(effect(&a, NET, "a.test:443"), Effect::Allow);
        let first = a.outside_content_lock();
        assert!(first.locked && first.locked_at.is_some());
        assert_eq!(first.source.as_deref(), Some("a.test:443"));
        assert_eq!(first.provenance, Provenance::Simulated);

        let before = approvals();
        assert_eq!(effect(&a, NET, "a.test:443"), Effect::Allow, "same site");
        assert_eq!(effect(&a, ActionKind::FileRead, &file), Effect::Allow);
        assert_eq!(effect(&a, ActionKind::FileWrite, &file), Effect::Allow);
        assert_eq!(effect(&a, SH, "rm x"), Effect::Deny, "a deny stays a deny");
        assert_eq!(effect(&a, NET, "no.test:443"), Effect::Deny);
        assert_eq!(approvals(), before, "none of these asked");

        assert_eq!(asks(&a, SH, "git status", false), Effect::Deny);
        assert_eq!(asks(&a, SH, "git status", true), Effect::Allow);
        assert_eq!(asks(&a, SH, "git status", true), Effect::Allow, "each time");
        assert_eq!(asks(&a, MCP, "files/read", false), Effect::Deny);
        assert_eq!(asks(&a, MCP, "files/read", true), Effect::Allow);
        assert_eq!(effect(&a, MCP, "files/read"), Effect::Allow, "now known");
        assert_eq!(asks(&a, MCP, "files/write", false), Effect::Deny);
        assert_eq!(asks(&a, NET, "b.test:443", true), Effect::Allow);
        assert_eq!(effect(&a, NET, "b.test:443"), Effect::Allow, "now known");
        assert_eq!(a.outside_content_lock(), first, "keeps the first");

        // A new contract does not clear it, and neither does a revoke.
        let mut contract = a.contract().unwrap();
        contract.id = "ctr_2".into();
        for r in &mut contract.rules {
            r.contract_id = "ctr_2".into();
        }
        let mut session = a.session().unwrap();
        (session.id, session.contract_id) = ("ses_2".into(), "ctr_2".into());
        a.replace_contract(contract, session).unwrap();
        assert_eq!(asks(&a, SH, "git status", false), Effect::Deny);
        a.revoke(Some(&["rul_1".to_owned()])).unwrap();
        assert_eq!(a.outside_content_lock(), first);

        a.clear_outside_content_lock();
        let off = a.outside_content_lock();
        assert!(!off.locked && off.locked_at.is_none() && off.source.is_none());
        assert_eq!(effect(&a, SH, "git status"), Effect::Allow);
        assert_eq!(*turned_on.lock().unwrap(), ["ses_1"], "once per off to on");
        assert_eq!(effect(&a, MCP, "files/read"), Effect::Allow);
        assert_eq!(*turned_on.lock().unwrap(), ["ses_1", "ses_2"]);
        // The allowed set was emptied by the clear, so the earlier site asks again.
        assert_eq!(asks(&a, NET, "a.test:443", false), Effect::Deny);
    }

    #[test]
    fn a_fetch_that_could_not_be_recorded_is_denied_and_does_not_lock() {
        let (ws, _) = dirs("lockaudit");
        let a = with_rules(&ws, &[(Effect::Allow, NET, "a.test:443")])
            .with_decision_observer(|_, _| Err(()));
        assert_eq!(effect(&a, NET, "a.test:443"), Effect::Deny);
        assert!(!a.outside_content_lock().locked);
    }

    #[test]
    fn a_poisoned_lock_reads_as_on() {
        let (ws, _) = dirs("lockpoison");
        let a = Arc::new(authorizer(&ws, TOKEN));
        let b = Arc::clone(&a);
        let _ = std::thread::spawn(move || {
            let _held = b.outside.lock().unwrap();
            panic!("poison");
        })
        .join();
        a.clear_outside_content_lock();
        assert!(a.outside_content_lock().locked);
        assert_eq!(asks(&a, SH, "git status", false), Effect::Deny);
    }

    /// The guidance reaches the response only: not the decision, and never with the requested text in it.
    #[test]
    fn guidance_is_outside_the_decision_and_never_echoes_the_request() {
        let (ws, _) = dirs("guide");
        let a = with_rules(&ws, &[(Effect::Deny, SH, "zq9deny")]);
        let seen = Arc::new(Mutex::new(Vec::<PolicyDecision>::new()));
        let s2 = Arc::clone(&seen);
        let a = a.with_decision_observer(move |_, d| {
            s2.lock().unwrap().push(d.clone());
            Ok(())
        });
        let w = ws.display();
        for (kind, raw) in [
            (SH, "zq9marker --x".to_owned()),
            (SH, "zq9marker && zq9marker".to_owned()),
            (SH, "zq9deny".to_owned()),
            (NET, "zq9marker.test:443".to_owned()),
            (MCP, "zq9marker/zq9marker".to_owned()),
            (ActionKind::FileRead, "/zq9marker".to_owned()),
            (ActionKind::FileWrite, format!("{w}/.claude/zq9marker.json")),
        ] {
            let r = a.authorize(&req(kind, &raw));
            let guidance = r.guidance.expect("every deny here has guidance");
            assert!(!guidance.contains("zq9"), "{raw}: {guidance}");
            let d = seen.lock().unwrap().pop().unwrap();
            assert_eq!(d.reason, r.reason);
            let d = serde_json::to_string(&d).unwrap();
            assert!(!d.contains(&guidance) && !d.contains("zq9"), "{d}");
        }
        assert_eq!(a.authorize(&req(SH, "git status")).guidance, None, "allow");
        for r in [
            HookRequest {
                session_token: "nope".into(),
                ..req(SH, "git")
            },
            HookRequest {
                version: 9,
                ..req(SH, "git")
            },
        ] {
            assert_eq!(a.authorize(&r).guidance, None);
        }
    }

    /// Grep at the root is denied inside `evaluate`, below the root by the search-root check. Same advice.
    #[test]
    fn a_denied_search_suggests_reading_files_one_at_a_time() {
        let (ws, _) = dirs("guidesearch");
        std::fs::create_dir_all(ws.join("src")).unwrap();
        let a = authorizer_with(&ws, TOKEN, &[(Effect::Deny, "/**/.env")]);
        for root in [ws.clone(), ws.join("src")] {
            let r = a.authorize(&HookRequest {
                tool_name: "Grep".into(),
                ..req(ActionKind::FileRead, root.to_str().unwrap())
            });
            assert_eq!(r.effect, Effect::Deny);
            assert!(r.guidance.unwrap().contains("one at a time with Read"));
        }
    }
}
