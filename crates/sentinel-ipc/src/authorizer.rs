use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use sentinel_policy::evaluate;
use sentinel_sandbox::{Context, Workspace, normalize};
use sentinel_types::{ActionKind, ActionRequest, ActionSource, ProtectedSession, SecurityContract};

use crate::{HookRequest, HookResponse, MAX_MESSAGE_BYTES, PROTOCOL_VERSION};

/// Holds one session and its contract and answers hook requests. Not wired into a running app yet.
pub struct Authorizer {
    session: ProtectedSession,
    contract: SecurityContract,
    token: String,
    workspace: Workspace,
    counter: AtomicU64,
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
            normalized_resource: Some(normalized),
            source: ActionSource::ClaudeCodeHook,
            payload_summary: None,
            // shortcut: epoch placeholder; real clock arrives with the audit log (P6-D1-01).
            requested_at: "1970-01-01T00:00:00Z".into(),
            provenance: self.session.provenance,
        };
        let v = evaluate(&action, Some(&self.session), Some(&self.contract));
        HookResponse::new(v.effect, &v.reason)
    }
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
            ],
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
}
