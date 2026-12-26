//! The shared hook server on a real socket, with approvals resolved through the command functions. Synthetic data only.
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;

use common::*;
use sentinel_desktop::{AppState, AuditStore, start_hook_server};
use sentinel_ipc::{HookRequest, HookResponse};
use sentinel_types::{ApprovalStatus, Effect, Provenance};
use serde_json::json;

fn ask(socket: &Path, req: &HookRequest) -> HookResponse {
    let mut stream = UnixStream::connect(socket).unwrap();
    let mut line = serde_json::to_string(req).unwrap();
    line.push('\n');
    stream.write_all(line.as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    serde_json::from_str(&reply).unwrap()
}

fn start(scratch: &Scratch, window: u32) -> (sentinel_desktop::Hook, AppState, String) {
    let hook = start_hook_server(
        &scratch.contract_file(),
        &scratch.workspace(),
        &scratch.0,
        window,
        Arc::new(AuditStore::in_memory(scratch.0.join("evidence")).unwrap()),
    )
    .unwrap();
    let token = std::fs::read_to_string(&hook.token_file).unwrap();
    let state = AppState::new(Some(hook.authorizer.clone()));
    (hook, state, token)
}

#[test]
fn approval_over_the_socket_is_resolved_through_the_commands() {
    let scratch = Scratch::new();
    let (hook, state, token) = start(&scratch, 30);
    // Files are private.
    for p in [&hook.socket, &hook.token_file] {
        assert_eq!(
            std::fs::metadata(p).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    for (decision, effect, status) in [
        ("approve", Effect::Allow, ApprovalStatus::Approved),
        ("deny", Effect::Deny, ApprovalStatus::Denied),
    ] {
        let mut req = hook_request(&scratch.workspace(), "git status");
        req.session_token = token.clone();
        let socket = hook.socket.clone();
        let asker = std::thread::spawn(move || ask(&socket, &req));
        let pending = wait_pending(&state);
        assert_eq!(pending.provenance, Provenance::Simulated);
        let done = state
            .resolve_approval(json!({ "approvalId": pending.id, "resolution": decision }))
            .unwrap();
        assert_eq!(done.status, status);
        assert_eq!(asker.join().unwrap().effect, effect);
    }
    // Unlisted commands are denied by default over the same socket.
    let mut req = hook_request(&scratch.workspace(), "rm -rf x");
    req.session_token = token;
    assert_eq!(ask(&hook.socket, &req).effect, Effect::Deny);
}

#[test]
fn wrong_token_denies_and_opens_no_approval() {
    let scratch = Scratch::new();
    let (hook, state, _) = start(&scratch, 30);
    let resp = ask(
        &hook.socket,
        &hook_request(&scratch.workspace(), "git status"),
    );
    assert_eq!(resp.effect, Effect::Deny);
    assert!(state.list_approvals(json!({})).unwrap().is_empty());
}

#[test]
fn refuses_existing_files_and_removes_its_own_on_drop() {
    let scratch = Scratch::new();
    let (hook, _, _) = start(&scratch, 30);
    let again = start_hook_server(
        &scratch.contract_file(),
        &scratch.workspace(),
        &scratch.0,
        30,
        Arc::new(AuditStore::in_memory(scratch.0.join("evidence")).unwrap()),
    );
    assert!(again.is_err());
    let (socket, token_file) = (hook.socket.clone(), hook.token_file.clone());
    drop(hook.server);
    assert!(!socket.exists() && !token_file.exists());
}

#[test]
fn bad_contract_does_not_start_a_server() {
    let scratch = Scratch::new();
    let mut contract = scratch.contract_json();
    contract["status"] = "proposed".into();
    let path = scratch.0.join("c.json");
    std::fs::write(&path, contract.to_string()).unwrap();
    let audit = || Arc::new(AuditStore::in_memory(scratch.0.join("evidence")).unwrap());
    // An invalid active contract is refused with the field, instead of starting and denying everything.
    let mut invalid = scratch.contract_json();
    invalid["rules"][0]["resource"] = "not a program".into();
    let invalid_path = scratch.0.join("invalid.json");
    std::fs::write(&invalid_path, invalid.to_string()).unwrap();
    let why = start_hook_server(&invalid_path, &scratch.workspace(), &scratch.0, 30, audit())
        .err()
        .unwrap();
    assert!(why.contains("rules[0].resource"), "{why}");
    assert!(start_hook_server(&path, &scratch.workspace(), &scratch.0, 30, audit()).is_err());
    assert!(
        start_hook_server(
            &scratch.0.join("missing.json"),
            &scratch.workspace(),
            &scratch.0,
            30,
            audit()
        )
        .is_err()
    );
    assert!(!scratch.0.join("hook.sock").exists() && !scratch.0.join("hook.token").exists());
}

#[test]
fn why_it_did_not_start_reaches_every_command() {
    // Only meaningful without the variables, which is how tests run.
    if std::env::var_os("SENTINEL_CONTRACT").is_some()
        || std::env::var_os("SENTINEL_WORKSPACE").is_some()
    {
        return;
    }
    let scratch = Scratch::new();
    let (chosen_later, server) = sentinel_desktop::start_from_env(&scratch.0.join("data"));
    assert!(server.is_none());
    let failed = AppState::new(None).with_startup_error("synthetic reason".to_owned());
    for (state, expected) in [
        (
            &chosen_later,
            "Choose the folder Claude works in on the Sessions screen first.",
        ),
        (
            &failed,
            "SENTINEL is not connected to an agent: synthetic reason",
        ),
    ] {
        for error in [
            state.list_approvals(json!({})).unwrap_err(),
            state.list_ai_accounts().unwrap_err(),
            state.list_agents().unwrap_err(),
        ] {
            assert_eq!(error.message, expected);
        }
    }
    // The log is open, so history still works.
    assert!(chosen_later.get_audit_history(json!({})).is_ok());
}

#[test]
fn each_run_has_its_own_recorded_session() {
    let scratch = Scratch::new();
    let audit = Arc::new(AuditStore::in_memory(scratch.0.join("evidence")).unwrap());
    let run = || {
        let hook = start_hook_server(
            &scratch.contract_file(),
            &scratch.workspace(),
            &scratch.0,
            30,
            Arc::clone(&audit),
        )
        .unwrap();
        hook.authorizer.session().unwrap().id
    };
    let (first, second) = (run(), run());
    assert!(first.starts_with("ses_") && second.starts_with("ses_"));
    assert_ne!(first, second);
    let events = AppState::new(None)
        .with_audit(Arc::clone(&audit))
        .get_audit_history(json!({ "sessionId": second }))
        .unwrap()
        .items;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].category, sentinel_types::EventCategory::Session);
}
