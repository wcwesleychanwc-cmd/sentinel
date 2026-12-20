use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use sentinel_policy::evaluate;
use sentinel_types::{ActionKind, ActionRequest, ActionSource, ProtectedSession, SecurityContract};

use crate::{HookRequest, HookResponse, MAX_MESSAGE_BYTES, PROTOCOL_VERSION};

/// Holds one session and its contract and answers hook requests. Not wired into a running app yet.
pub struct Authorizer {
    session: ProtectedSession,
    contract: SecurityContract,
    token: String,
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

/// shortcut: replaced by the sentinel-sandbox normalizer (P4-D1-01, parallel branch). No
/// canonicalization or symlink resolution; the evaluator still rejects `.`/`..` segments.
fn normalize(kind: ActionKind, raw: &str) -> Option<String> {
    match kind {
        ActionKind::FileRead | ActionKind::FileWrite => {
            raw.starts_with('/').then(|| raw.to_owned())
        }
        ActionKind::ShellExec => {
            // Program name only is matched, so anything that can chain or substitute another
            // program is denied. shortcut: also denies harmless quoted metacharacters.
            if raw.contains([
                ';', '&', '|', '`', '$', '(', ')', '<', '>', '\n', '\r', '\\',
            ]) {
                return None;
            }
            // The program must be a bare name: a path or quoted token could name a file the agent
            // just created. Only space and tab separate tokens, so no other whitespace is tolerated.
            if raw
                .chars()
                .any(|c| c.is_whitespace() && c != ' ' && c != '\t')
            {
                return None;
            }
            let first = raw.split([' ', '\t']).next()?;
            (!first.is_empty() && !first.contains(['/', '\'', '"', '='])).then(|| first.to_owned())
        }
        ActionKind::NetworkConnect => Some(raw.to_lowercase()),
        ActionKind::McpCall => Some(raw.to_owned()),
        // The hook never sends these; deny rather than guess.
        ActionKind::FileDelete | ActionKind::SecretAccess => None,
    }
}

impl Authorizer {
    pub fn new(session: ProtectedSession, contract: SecurityContract, token: String) -> Self {
        Self {
            session,
            contract,
            token,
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
        let Some(normalized) = normalize(req.action_kind, &req.raw_resource) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_program_must_be_a_bare_name() {
        for raw in [
            "/ws/tmp/ls x",
            "./ls",
            "'/tmp/d/ls p'/evil x",
            "\"ls\" x",
            "ls\u{00a0}x",
            " ls",
            "A=1 ls",
        ] {
            assert_eq!(normalize(ActionKind::ShellExec, raw), None, "{raw:?}");
        }
        assert_eq!(
            normalize(ActionKind::ShellExec, "ls -la").as_deref(),
            Some("ls")
        );
        assert_eq!(
            normalize(ActionKind::ShellExec, "git status").as_deref(),
            Some("git")
        );
    }
}
