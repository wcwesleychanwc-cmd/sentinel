//! Safety drill, outside-content lock and rule usage through the hook socket and the command functions.
//! Synthetic data only.
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;

use common::*;
use sentinel_desktop::{AppState, AuditStore, start_hook_server};
use sentinel_ipc::{HookRequest, HookResponse};
use sentinel_types::{ActionKind, Effect, ErrorCode, EventCategory, SecurityEvent};
use serde_json::{Value, json};

fn ask(socket: &Path, req: &HookRequest) -> HookResponse {
    let mut stream = UnixStream::connect(socket).unwrap();
    let mut line = serde_json::to_string(req).unwrap();
    line.push('\n');
    stream.write_all(line.as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    serde_json::from_str(&reply).unwrap()
}

struct Rig {
    hook: sentinel_desktop::Hook,
    state: AppState,
    token: String,
    audit: Arc<AuditStore>,
    scratch: Scratch,
}

/// The shared contract (`ls` allowed, `git` asks) plus one allowed site.
fn rig() -> Rig {
    let scratch = Scratch::new();
    let mut contract = scratch.contract_json();
    contract["rules"].as_array_mut().unwrap().push(json!({
        "id": "rul_3", "contractId": "ctr_1", "effect": "allow",
        "actionKind": "network_connect", "resource": "docs.test:443", "enabled": true
    }));
    let file = scratch.0.join("contract.json");
    std::fs::write(&file, contract.to_string()).unwrap();
    let audit = Arc::new(AuditStore::open(&scratch.0.join("data")).unwrap());
    let hook = start_hook_server(
        &file,
        &scratch.workspace(),
        &scratch.0,
        30,
        Arc::clone(&audit),
    )
    .unwrap();
    let token = std::fs::read_to_string(&hook.token_file).unwrap();
    let state = AppState::new(Some(hook.authorizer.clone())).with_audit(Arc::clone(&audit));
    Rig {
        hook,
        state,
        token,
        audit,
        scratch,
    }
}

impl Rig {
    fn request(&self, kind: ActionKind, resource: &str) -> HookRequest {
        let mut r = hook_request(&self.scratch.workspace(), resource);
        r.session_token = self.token.clone();
        r.action_kind = kind;
        r
    }
    fn run(&self, resource: &str) -> HookResponse {
        ask(
            &self.hook.socket,
            &self.request(ActionKind::ShellExec, resource),
        )
    }
    fn fetch(&self) -> HookResponse {
        let req = self.request(ActionKind::NetworkConnect, "docs.test:443");
        ask(&self.hook.socket, &req)
    }
    fn history(&self) -> Vec<SecurityEvent> {
        self.state.get_audit_history(json!({})).unwrap().items
    }
    fn lock_events(&self) -> Vec<Value> {
        self.history()
            .into_iter()
            .filter_map(|e| e.details?.get("outsideContentLock").cloned())
            .collect()
    }
    fn clear(&self) -> bool {
        self.state
            .clear_outside_content_lock(json!({ "userConfirmed": true }))
            .unwrap()
            .locked
    }
}

#[test]
fn a_command_after_a_fetch_waits_until_the_lock_is_cleared() {
    let r = rig();
    assert_eq!(r.run("ls").effect, Effect::Allow);
    assert!(!r.clear(), "already off");
    assert!(r.lock_events().is_empty(), "nothing to record");

    assert_eq!(r.fetch().effect, Effect::Allow);
    let lock = r.state.get_outside_content_lock().unwrap();
    assert_eq!(lock.source.as_deref(), Some("docs.test:443"));
    assert_eq!(r.lock_events(), ["on"]);

    let held = {
        let (socket, req) = (
            r.hook.socket.clone(),
            r.request(ActionKind::ShellExec, "ls"),
        );
        std::thread::spawn(move || ask(&socket, &req))
    };
    let pending = wait_pending(&r.state);
    r.state
        .resolve_approval(json!({ "approvalId": pending.id, "resolution": "deny" }))
        .unwrap();
    let held = held.join().unwrap();
    assert_eq!(held.effect, Effect::Deny);
    assert!(held.guidance.unwrap().contains("The user said no."));

    assert_eq!(
        code(
            r.state
                .clear_outside_content_lock(json!({ "userConfirmed": false }))
        ),
        ErrorCode::ApprovalRequired
    );
    assert!(r.state.get_outside_content_lock().unwrap().locked);
    assert!(!r.clear());
    assert_eq!(r.lock_events(), ["off", "on"], "newest first");
    assert_eq!(r.run("ls").effect, Effect::Allow);
    // The site is never recorded by the lock.
    for e in r.history() {
        if e.category == EventCategory::Session {
            assert!(!serde_json::to_string(&e).unwrap().contains("docs.test"));
        }
    }
}

#[test]
fn a_clear_that_cannot_be_recorded_leaves_the_lock_on() {
    let r = rig();
    assert_eq!(r.fetch().effect, Effect::Allow);
    r.audit.close_for_test();
    assert_eq!(
        code(
            r.state
                .clear_outside_content_lock(json!({ "userConfirmed": true }))
        ),
        ErrorCode::Internal
    );
    assert!(r.state.get_outside_content_lock().unwrap().locked);
}

#[test]
fn guidance_and_requested_text_stay_out_of_the_audit_log() {
    let r = rig();
    let reply = r.run("zq9marker --flag");
    let guidance = reply.guidance.unwrap();
    assert!(guidance.contains("these commands: ls."), "{guidance}");
    let log = serde_json::to_string(&r.history()).unwrap();
    assert!(
        !log.contains("zq9marker") && !log.contains("Retrying"),
        "{log}"
    );
}

#[test]
fn rule_usage_counts_allowed_hook_requests_and_not_the_drill() {
    let r = rig();
    let usage = || {
        r.state
            .get_rule_usage(json!({ "contractId": "ctr_1" }))
            .unwrap()
    };
    assert_eq!(usage().allowed_actions, 0);
    assert_eq!(r.run("ls").effect, Effect::Allow);
    assert_eq!(r.run("curl x").effect, Effect::Deny);
    let before = usage();
    assert_eq!(before.allowed_actions, 1);
    assert_eq!(before.used_rule_ids, ["rul_1"]);

    let events = r.history().len();
    let report = r.state.run_safety_drill().unwrap();
    assert_eq!(report.contract_id, "ctr_1");
    assert_eq!(report.results.len(), 20);
    assert_eq!(usage(), before);
    assert_eq!(r.history().len(), events);
    assert_eq!(
        code(r.state.get_rule_usage(json!({ "contractId": "ctr_nope" }))),
        ErrorCode::NotFound
    );
}

#[test]
fn tighten_adds_rules_once_and_records_it() {
    let r = rig();
    // `git` asks already; a wide-open one is needed for something to add.
    let created = r
        .state
        .create_contract(json!({
            "agentId": AGENT_ID, "name": "open", "userConfirmed": true,
            "rules": [{ "effect": "allow", "actionKind": "shell_exec", "resource": "curl",
                        "enabled": true }]
        }))
        .unwrap();
    let request = json!({ "contractId": created.id, "attackIds": ["upload_with_curl"] });
    let out = r.state.tighten_contract(request.clone()).unwrap();
    assert_eq!(out.added_rule_ids.len(), 1);
    assert_eq!(r.run("curl x").effect, Effect::Deny);
    assert!(
        r.state
            .tighten_contract(request)
            .unwrap()
            .added_rule_ids
            .is_empty()
    );
    let tightened: Vec<Value> = r
        .history()
        .into_iter()
        .filter_map(|e| e.details?.get("addedRuleIds").cloned())
        .collect();
    assert_eq!(tightened, [json!(out.added_rule_ids)]);
    assert_eq!(
        code(
            r.state
                .tighten_contract(json!({ "contractId": "ctr_1", "attackIds": ["open_netcat"] }))
        ),
        ErrorCode::Conflict
    );
}
