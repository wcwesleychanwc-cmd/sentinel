//! Contracts list and permission revoke through the hook socket and the command functions. Synthetic data only.
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use sentinel_desktop::{AppState, AuditStore, start_hook_server};
use sentinel_types::{
    ContractStatus, Effect, ErrorCode, EventCategory, RevokePermissionsResponse, SecurityContract,
    SecurityEvent,
};
use serde_json::{Value, json};

fn ask(socket: &Path, req: &sentinel_ipc::HookRequest) -> sentinel_ipc::HookResponse {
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

fn rig() -> Rig {
    let scratch = Scratch::new();
    let audit = Arc::new(AuditStore::open(&scratch.0.join("data")).unwrap());
    let hook = start_hook_server(
        &scratch.contract_file(),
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
    fn run(&self, resource: &str) -> sentinel_ipc::HookResponse {
        let mut r = hook_request(&self.scratch.workspace(), resource);
        r.session_token = self.token.clone();
        ask(&self.hook.socket, &r)
    }
    fn revoke(
        &self,
        req: Value,
    ) -> Result<RevokePermissionsResponse, sentinel_types::ErrorEnvelope> {
        self.state.revoke_permissions(req)
    }
    fn events(&self, category: EventCategory) -> Vec<SecurityEvent> {
        self.state
            .get_audit_history(json!({}))
            .unwrap()
            .items
            .into_iter()
            .filter(|e| e.category == category)
            .collect()
    }
}

#[test]
fn sec08_revoked_rule_denies_the_next_request_with_reason_revoked() {
    let r = rig();
    assert_eq!(r.run("ls").effect, Effect::Allow);
    let out = r
        .revoke(json!({ "contractId": "ctr_1", "ruleIds": ["rul_1"] }))
        .unwrap();
    assert_eq!(out.revoked_rule_ids, ["rul_1"]);
    assert!(!out.contract.rules[0].enabled);
    assert_eq!(r.run("ls").effect, Effect::Deny);

    let decisions = r.events(EventCategory::Decision);
    let codes: Vec<&str> = decisions
        .iter()
        .map(|e| {
            e.details.as_ref().unwrap()["decision"]["reasonCode"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(codes, ["revoked", "explicit_allow"], "newest first");

    // The listing shows the narrower contract.
    let listed = r.state.list_contracts(json!({})).unwrap();
    assert_eq!(listed, [out.contract]);
}

#[test]
fn a_revoke_is_audited_with_ids_only_and_a_whole_revoke_also_logs_the_session_stop() {
    let r = rig();
    r.revoke(json!({ "contractId": "ctr_1", "ruleIds": ["rul_1"] }))
        .unwrap();
    // Only the session start so far.
    assert_eq!(r.events(EventCategory::Session).len(), 1);
    let c = r.events(EventCategory::Contract);
    assert_eq!(c.len(), 1);
    assert_eq!(
        Value::Object(c[0].details.clone().unwrap()),
        json!({ "contractId": "ctr_1", "revokedRuleIds": ["rul_1"], "status": "active" })
    );

    let out = r.revoke(json!({ "contractId": "ctr_1" })).unwrap();
    assert_eq!(out.contract.status, ContractStatus::Revoked);
    let c = r.events(EventCategory::Contract);
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].details.as_ref().unwrap()["status"], "revoked");
    let s = r.events(EventCategory::Session);
    assert_eq!(s.len(), 2);
    assert_eq!(
        s[0].details.as_ref().unwrap()["state"],
        "stopping",
        "{:?}",
        s[0]
    );
    // Nothing recorded carries a resource.
    let all = serde_json::to_string(&r.state.get_audit_history(json!({})).unwrap()).unwrap();
    assert!(!all.contains("\"ls\""), "{all}");
}

#[test]
fn a_whole_revoke_denies_every_request_and_a_waiting_approval_at_once() {
    let r = rig();
    let mut gated = hook_request(&r.scratch.workspace(), "git status");
    gated.session_token = r.token.clone();
    let socket = r.hook.socket.clone();
    let waiter = std::thread::spawn(move || ask(&socket, &gated));
    wait_pending(&r.state);
    let t = Instant::now();
    r.revoke(json!({ "contractId": "ctr_1" })).unwrap();
    let answer = waiter.join().unwrap();
    assert_eq!(answer.effect, Effect::Deny);
    assert!(t.elapsed() < Duration::from_secs(10), "window is 30 s");
    assert_eq!(r.run("ls").effect, Effect::Deny);
    assert_eq!(r.run("git status").effect, Effect::Deny);
}

#[test]
fn a_failed_audit_append_does_not_undo_the_revoke() {
    let r = rig();
    r.audit.close_for_test();
    let out = r.revoke(json!({ "contractId": "ctr_1", "ruleIds": ["rul_1"] }));
    assert!(out.is_ok());
    // A denied request cannot be recorded either, and stays a deny.
    assert_eq!(r.run("ls").effect, Effect::Deny);
}

#[test]
fn list_contracts_filters_by_status() {
    let r = rig();
    let one = |req: Value| -> Vec<SecurityContract> { r.state.list_contracts(req).unwrap() };
    assert_eq!(one(json!({})).len(), 1);
    assert_eq!(one(json!({ "status": "active" })).len(), 1);
    assert_eq!(one(json!({ "agentId": AGENT_ID })).len(), 1);
    assert!(one(json!({ "status": "revoked" })).is_empty());
    assert!(one(json!({ "agentId": "agt_other" })).is_empty());
    r.revoke(json!({ "contractId": "ctr_1" })).unwrap();
    assert!(one(json!({ "status": "active" })).is_empty());
    assert_eq!(one(json!({ "status": "revoked" })).len(), 1);
}

#[test]
fn revoke_errors_map_and_change_nothing() {
    let r = rig();
    let before = r.state.list_contracts(json!({})).unwrap();
    let code_of = |req: Value| code(r.revoke(req));
    assert_eq!(
        code_of(json!({ "contractId": "ctr_nope" })),
        ErrorCode::NotFound
    );
    assert_eq!(
        code_of(json!({ "contractId": "ctr_1", "ruleIds": ["rul_2"] })),
        ErrorCode::InvalidArgument,
        "require_approval rule"
    );
    assert_eq!(
        code_of(json!({ "contractId": "ctr_1", "ruleIds": ["rul_nope"] })),
        ErrorCode::NotFound
    );
    assert_eq!(
        code_of(json!({ "contractId": "ctr_1", "ruleIds": [] })),
        ErrorCode::InvalidArgument
    );
    for bad in [
        json!({}),
        json!({ "contractId": 5 }),
        json!({ "contractId": "ctr_1", "extra": 1 }),
    ] {
        assert_eq!(code_of(bad), ErrorCode::InvalidArgument);
    }
    assert_eq!(r.state.list_contracts(json!({})).unwrap(), before);
    assert!(r.events(EventCategory::Contract).is_empty());
    assert_eq!(r.run("ls").effect, Effect::Allow);
    // Revoking twice is a conflict.
    r.revoke(json!({ "contractId": "ctr_1" })).unwrap();
    assert_eq!(
        code_of(json!({ "contractId": "ctr_1" })),
        ErrorCode::Conflict
    );
    assert_eq!(
        code(r.state.list_contracts(json!({ "status": "bogus" }))),
        ErrorCode::InvalidArgument
    );
}

#[test]
fn without_a_server_or_log_the_commands_are_transport_unavailable() {
    let bare = AppState::new(None);
    assert_eq!(
        code(bare.list_contracts(json!({}))),
        ErrorCode::TransportUnavailable
    );
    assert_eq!(
        code(bare.revoke_permissions(json!({ "contractId": "ctr_1" }))),
        ErrorCode::TransportUnavailable
    );
    // A server without an audit log: revoking would go unrecorded, so it is refused.
    let scratch = Scratch::new();
    let no_log = AppState::new(Some(scratch.authorizer(30)));
    assert_eq!(
        code(no_log.revoke_permissions(json!({ "contractId": "ctr_1" }))),
        ErrorCode::TransportUnavailable
    );
    assert_eq!(no_log.list_contracts(json!({})).unwrap().len(), 1);
}
