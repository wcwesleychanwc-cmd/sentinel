use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use sentinel_policy::{evaluate, search_root_verdict};
use sentinel_sandbox::{Context, Workspace, normalize};
use sentinel_sessions::{ApprovalError, ApprovalQueue};
use sentinel_types::{
    ActionKind, ActionRequest, ActionSource, ApprovalRequest, ApprovalStatus, Effect,
    ListApprovalsRequest, ProtectedSession, Resolution, SecurityContract,
};

use crate::{
    DEFAULT_APPROVAL_WINDOW_SECS, HookRequest, HookResponse, MAX_MESSAGE_BYTES, PROTOCOL_VERSION,
    utc_now,
};

/// Longest sleep between expiry checks while waiting. A decision wakes the waiter at once.
const POLL: Duration = Duration::from_millis(250);

/// Called with (approval id, action kind, tool name) when an approval opens. Never gets the resource.
type ApprovalObserver = Box<dyn Fn(&str, ActionKind, &str) + Send + Sync>;

/// Holds one session and its contract and answers hook requests. Not wired into a running app yet.
/// A `require_approval` verdict blocks the caller until `resolve_approval` decides or the window ends.
pub struct Authorizer {
    session: ProtectedSession,
    contract: SecurityContract,
    token: String,
    workspace: Workspace,
    counter: AtomicU64,
    approvals: Mutex<ApprovalQueue>,
    wake: Condvar,
    window_secs: u32,
    observer: Option<ApprovalObserver>,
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
            session,
            contract,
            token,
            workspace,
            counter: AtomicU64::new(0),
            approvals: Mutex::new(ApprovalQueue::default()),
            wake: Condvar::new(),
            window_secs: DEFAULT_APPROVAL_WINDOW_SECS,
            observer: None,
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

    /// Opens an approval for `action` and blocks until it is decided or expires. Allows only when
    /// `consume` allows; every error path denies.
    fn await_approval(&self, n: u64, action: &ActionRequest, tool: &str) -> HookResponse {
        let id = format!("apr_{n:026}");
        let unavailable = || HookResponse::deny("approval unavailable");
        let Ok(mut queue) = self.approvals.lock() else {
            return unavailable();
        };
        let window = self.window_secs;
        if queue
            .request(id.clone(), action, Some(window), &utc_now())
            .is_err()
        {
            return unavailable();
        }
        drop(queue);
        if let Some(observer) = &self.observer {
            observer(&id, action.action_kind, tool);
        }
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
        let denied = queue
            .list(&ListApprovalsRequest {
                status: None,
                session_id: None,
            })
            .iter()
            .any(|a| a.id == id && a.status == ApprovalStatus::Denied);
        match queue.consume(&id, &action.id, &utc_now()) {
            Effect::Allow => HookResponse::new(Effect::Allow, "Approved."),
            _ if denied => HookResponse::deny("Approval was denied."),
            _ => HookResponse::deny("Approval expired."),
        }
    }

    pub fn authorize(&self, req: &HookRequest) -> HookResponse {
        if req.version != PROTOCOL_VERSION {
            return HookResponse::deny("unsupported protocol version");
        }
        // An empty configured token never authenticates anyone.
        if self.token.is_empty() || !ct_eq(self.token.as_bytes(), req.session_token.as_bytes()) {
            return HookResponse::deny("invalid session token");
        }
        let normalized = match req.action_kind {
            // The sandbox has no MCP normalizer; the evaluator validates the name itself.
            ActionKind::McpCall => Ok(req.raw_resource.clone()),
            // The hook never sends these; deny rather than guess.
            ActionKind::SecretAccess | ActionKind::FileDelete => Err(()),
            kind => {
                let ctx = Context {
                    workspace: self.workspace.clone(),
                    cwd: req.cwd.clone(),
                };
                normalize(kind, &req.raw_resource, &ctx).map_err(|_| ())
            }
        };
        let Ok(normalized) = normalized else {
            return HookResponse::deny("resource could not be normalized");
        };
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let action = ActionRequest {
            id: format!("act_{n:026}"),
            session_id: self.session.id.clone(),
            agent_id: self.session.agent_id.clone(),
            action_kind: req.action_kind,
            resource: req.raw_resource.clone(),
            normalized_resource: Some(normalized.clone()),
            source: ActionSource::ClaudeCodeHook,
            payload_summary: None,
            requested_at: utc_now(),
            provenance: self.session.provenance,
        };
        let mut v = evaluate(&action, Some(&self.session), Some(&self.contract));
        // Grep and Glob send a search root; a deny or approval glob rule above it can still match files below.
        if req.action_kind == ActionKind::FileRead
            && matches!(req.tool_name.as_str(), "Grep" | "Glob")
            && v.effect != Effect::Deny
            && let Some(hit) = search_root_verdict(&self.contract, &normalized)
            && (hit.effect == Effect::Deny || v.effect == Effect::Allow)
        {
            v = hit;
        }
        if v.effect == Effect::RequireApproval {
            return self.await_approval(n, &action, &req.tool_name);
        }
        HookResponse::new(v.effect, &v.reason)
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
        for _ in 0..200 {
            if let Some(p) = a
                .pending_approvals()
                .into_iter()
                .find(|p| !known.contains(&p.id))
            {
                return p;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no pending approval appeared");
    }

    #[test]
    fn approve_from_another_thread_allows() {
        let (a, path) = gated("approve", 5);
        let h = spawn_req(&a, &path);
        let p = wait_pending(&a, &[]);
        assert_eq!(p.status, ApprovalStatus::Pending);
        a.resolve_approval(&p.id, true).unwrap();
        let r = h.join().unwrap();
        assert_eq!(r.effect, Effect::Allow, "{}", r.reason);
    }

    #[test]
    fn deny_from_another_thread_denies() {
        let (a, path) = gated("denyres", 5);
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
        let (a, path) = gated("single", 5);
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
}
