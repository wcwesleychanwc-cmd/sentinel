//! Synthetic fixtures shared by the integration tests. Unix only.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use sentinel_desktop::AppState;
use sentinel_ipc::simulated_session;
use sentinel_ipc::{Authorizer, HookRequest, HookResponse};
use sentinel_sandbox::Workspace;
use sentinel_types::{ActionKind, ApprovalRequest, ErrorCode, SecurityContract};
use serde_json::{Value, json};

pub const TOKEN: &str = "synthetic-token";
pub const AGENT_ID: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
static N: AtomicU32 = AtomicU32::new(0);

/// Short temp dir (macOS socket paths max about 104 bytes) holding a canonical `ws` directory.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Self {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sdk{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("ws")).unwrap();
        Self(dir.canonicalize().unwrap())
    }
    pub fn workspace(&self) -> PathBuf {
        self.0.join("ws")
    }
    /// `ls` is allowed and `git` needs approval.
    pub fn contract_json(&self) -> Value {
        let rule = |id: &str, effect: &str, resource: &str| {
            json!({ "id": id, "contractId": "ctr_1", "effect": effect, "actionKind": "shell_exec",
                    "resource": resource, "enabled": true })
        };
        json!({
            "id": "ctr_1", "agentId": AGENT_ID, "name": "synthetic", "status": "active",
            "defaultEffect": "deny",
            "rules": [rule("rul_1", "allow", "ls"), rule("rul_2", "require_approval", "git")],
            "approvedAt": "2026-12-20T00:00:00Z", "provenance": "simulated",
            "createdAt": "2026-12-20T00:00:00Z", "updatedAt": "2026-12-20T00:00:00Z"
        })
    }
    pub fn contract_file(&self) -> PathBuf {
        let path = self.0.join("contract.json");
        fs::write(&path, self.contract_json().to_string()).unwrap();
        path
    }
    pub fn authorizer(&self, window_secs: u32) -> Arc<Authorizer> {
        let contract: SecurityContract = serde_json::from_value(self.contract_json()).unwrap();
        let root = self.workspace();
        let session = simulated_session(&contract, root.to_str().unwrap());
        let workspace = Workspace::new(&root).unwrap();
        Arc::new(
            Authorizer::new(session, contract, TOKEN.to_owned(), workspace)
                .with_approval_window(window_secs),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn hook_request(cwd: &Path, resource: &str) -> HookRequest {
    HookRequest {
        version: 1,
        session_token: TOKEN.to_owned(),
        tool_name: "Bash".to_owned(),
        action_kind: ActionKind::ShellExec,
        raw_resource: resource.to_owned(),
        cwd: cwd.to_str().unwrap().to_owned(),
        tool_use_id: "tu_synthetic".to_owned(),
    }
}

/// Calls `authorize` from a thread, like the hook would.
pub fn spawn_hook(
    authorizer: &Arc<Authorizer>,
    cwd: &Path,
    resource: &str,
) -> JoinHandle<HookResponse> {
    let (authorizer, req) = (Arc::clone(authorizer), hook_request(cwd, resource));
    std::thread::spawn(move || authorizer.authorize(&req))
}

/// Polls `list_approvals` until one is pending.
pub fn wait_pending(state: &AppState) -> ApprovalRequest {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let pending = state
            .list_approvals(json!({ "status": "pending" }))
            .unwrap();
        if let Some(first) = pending.into_iter().next() {
            return first;
        }
        assert!(Instant::now() < deadline, "no approval became pending");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn code(result: Result<impl std::fmt::Debug, sentinel_types::ErrorEnvelope>) -> ErrorCode {
    result.unwrap_err().code
}
