//! Audit log and evidence export through the hook socket and the command functions. Synthetic data only.
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;

use common::*;
use sentinel_desktop::{AUDIT_FILE, AppState, AuditStore, start_hook_server};
use sentinel_types::{
    Effect, ErrorCode, EventCategory, EvidenceReport, GetAuditHistoryResponse, PolicyDecision,
    Provenance,
};
use serde_json::{Value, json};

const SECRET: &str = "sk-live-PLANTED-0123456789";

fn ask(socket: &Path, req: &sentinel_ipc::HookRequest) -> sentinel_ipc::HookResponse {
    let mut stream = UnixStream::connect(socket).unwrap();
    let mut line = serde_json::to_string(req).unwrap();
    line.push('\n');
    stream.write_all(line.as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    serde_json::from_str(&reply).unwrap()
}

/// A file-backed log in `<scratch>/data`, a running hook server and an `AppState` over both.
fn start(scratch: &Scratch) -> (sentinel_desktop::Hook, AppState, String) {
    let (hook, state, token, _) = start_with_store(scratch);
    (hook, state, token)
}

fn start_with_store(
    scratch: &Scratch,
) -> (sentinel_desktop::Hook, AppState, String, Arc<AuditStore>) {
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
    (hook, state, token, audit)
}

fn history(state: &AppState, req: Value) -> GetAuditHistoryResponse {
    state.get_audit_history(req).unwrap()
}

fn all_bytes(dir: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(all_bytes(&path));
        } else {
            out.extend(std::fs::read(path).unwrap());
        }
    }
    out
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

#[test]
fn commands_fail_closed_without_a_log_and_reject_bad_arguments() {
    let bare = AppState::new(None);
    assert_eq!(
        code(bare.get_audit_history(json!({}))),
        ErrorCode::TransportUnavailable
    );
    assert_eq!(
        code(bare.export_evidence_report(json!({ "format": "json" }))),
        ErrorCode::TransportUnavailable
    );
    let scratch = Scratch::new();
    let (_hook, state, _) = start(&scratch);
    for bad in [
        json!({ "limit": 201 }),
        json!({ "limit": 0 }),
        json!({ "cursor": "garbage" }),
        json!({ "from": "yesterday" }),
    ] {
        assert_eq!(
            code(state.get_audit_history(bad)),
            ErrorCode::InvalidArgument
        );
    }
    assert_eq!(
        code(state.get_audit_history(json!({ "unknown": 1 }))),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(state.export_evidence_report(json!({ "format": "pdf" }))),
        ErrorCode::InvalidArgument
    );
    assert_eq!(
        code(state.export_evidence_report(json!({ "format": "json", "sessionIds": ["ses_nope"] }))),
        ErrorCode::NotFound
    );
}

#[test]
fn every_decision_is_recorded_without_the_resource_and_exports_are_redacted() {
    let scratch = Scratch::new();
    let (hook, state, token) = start(&scratch);
    let req = |resource: &str, tok: &str| {
        let mut r = hook_request(&scratch.workspace(), resource);
        r.session_token = tok.to_owned();
        ask(&hook.socket, &r).effect
    };
    assert_eq!(req(&format!("ls --token={SECRET}"), &token), Effect::Allow);
    assert_eq!(req(&format!("rm -rf {SECRET}"), &token), Effect::Deny);
    // A refused request is a warning event, not a decision.
    assert_eq!(req(&format!("ls {SECRET}"), "wrong"), Effect::Deny);

    // An approval, approved from the app side.
    let mut gated = hook_request(&scratch.workspace(), &format!("git push {SECRET}"));
    gated.session_token = token.clone();
    let socket = hook.socket.clone();
    let asker = std::thread::spawn(move || ask(&socket, &gated));
    let pending = wait_pending(&state);
    state
        .resolve_approval(json!({ "approvalId": pending.id, "resolution": "approve" }))
        .unwrap();
    assert_eq!(asker.join().unwrap().effect, Effect::Allow);

    let page = history(&state, json!({}));
    let by = |c: EventCategory| {
        page.items
            .iter()
            .filter(|e| e.category == c)
            .collect::<Vec<_>>()
    };
    let decisions = by(EventCategory::Decision);
    assert_eq!(decisions.len(), 3, "allow, deny and approved-allow");
    assert_eq!(by(EventCategory::Approval).len(), 2, "opened and approved");
    assert_eq!(by(EventCategory::Integration).len(), 1);
    assert_eq!(by(EventCategory::Session).len(), 1, "session start");
    assert_eq!(page.items.len(), 7);
    assert_eq!(page.next_cursor, None);
    for e in &decisions {
        assert_eq!(e.provenance, Provenance::Simulated);
        let d: PolicyDecision =
            serde_json::from_value(e.details.clone().unwrap()["decision"].clone()).unwrap();
        assert_eq!(e.decision_id.as_deref(), Some(d.id.as_str()));
    }
    assert!(
        decisions
            .iter()
            .any(|e| { e.details.as_ref().unwrap()["decision"]["approvalId"].is_string() })
    );

    // Paging is stable: one event per page walks all seven without a repeat.
    let (mut ids, mut cursor) = (Vec::new(), None::<String>);
    loop {
        let p = history(&state, json!({ "limit": 1, "cursor": cursor }));
        ids.extend(p.items.into_iter().map(|e| e.id));
        match p.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
    }
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(ids.len(), 7);
    assert_eq!(sorted.len(), 7);

    // Reports, both formats, scoped to the session.
    let session = decisions[0].session_id.clone().unwrap();
    let mut files = Vec::new();
    for format in ["json", "markdown"] {
        let r: EvidenceReport = state
            .export_evidence_report(json!({ "format": format, "sessionIds": [session] }))
            .unwrap();
        assert!(r.redacted && r.provenance == Provenance::Simulated);
        assert_eq!(
            (
                r.summary.decisions_total,
                r.summary.allowed,
                r.summary.denied,
                r.summary.require_approval
            ),
            (3, 2, 1, 1)
        );
        assert_eq!(
            r.limitations.len(),
            9,
            "six unverified capabilities, the simulated session, uncovered paths and hook refusals"
        );
        let path = r.output_path.unwrap();
        assert!(path.starts_with(scratch.0.join("data/evidence").to_str().unwrap()));
        files.push(std::fs::read(path).unwrap());
    }
    assert!(String::from_utf8_lossy(&files[1]).contains("Provenance: simulated"));

    // The planted secret is nowhere: not in the database files, a history page or either report.
    let db = all_bytes(&scratch.0.join("data"));
    assert!(contains(&db, "dec_"), "the log must hold the decisions");
    assert!(std::fs::metadata(scratch.0.join("data").join(AUDIT_FILE)).is_ok());
    for needle in [SECRET, "sk-live", "PLANTED", "rm -rf", "git push"] {
        assert!(!contains(&db, needle), "{needle} in the audit files");
        assert!(!serde_json::to_string(&page).unwrap().contains(needle));
        for f in &files {
            assert!(!contains(f, needle), "{needle} in a report");
        }
    }
}

#[test]
fn no_hook_server_starts_when_the_audit_log_cannot_open() {
    let scratch = Scratch::new();
    // A data directory that sits under a regular file cannot be created.
    let blocker = scratch.0.join("blocker");
    std::fs::write(&blocker, "x").unwrap();
    let (state, server) = sentinel_desktop::start_from_env(&blocker.join("data"));
    assert!(server.is_none());
    let error = state.list_approvals(json!({})).unwrap_err();
    assert_eq!(error.code, ErrorCode::TransportUnavailable);
    assert!(
        error.message.starts_with(
            "SENTINEL is not connected to an agent: The audit log could not be opened"
        ),
        "{}",
        error.message
    );
    assert_eq!(
        code(state.get_audit_history(json!({}))),
        ErrorCode::TransportUnavailable
    );
}

#[test]
fn a_decision_that_cannot_be_recorded_is_denied_over_the_socket() {
    let scratch = Scratch::new();
    let (hook, state, token, audit) = start_with_store(&scratch);
    let mut allowed = hook_request(&scratch.workspace(), "ls");
    allowed.session_token = token.clone();
    assert_eq!(ask(&hook.socket, &allowed).effect, Effect::Allow);
    // The log breaks after startup: the same request must now deny, and say why.
    audit.close_for_test();
    let resp = ask(&hook.socket, &allowed);
    assert_eq!(
        (resp.effect, resp.reason.as_str()),
        (Effect::Deny, "audit log unavailable")
    );
    // A request that was a deny anyway keeps its own reason.
    let mut denied = hook_request(&scratch.workspace(), "rm -rf x");
    denied.session_token = token;
    let resp = ask(&hook.socket, &denied);
    assert_eq!(resp.effect, Effect::Deny);
    assert_ne!(resp.reason, "audit log unavailable");
    // Reading history from the broken log is an error, not stale data.
    assert_eq!(
        code(state.get_audit_history(json!({}))),
        ErrorCode::Internal
    );
}

/// Deleting or replacing the database under a running app must not let allows go unrecorded.
#[test]
fn a_deleted_or_replaced_log_turns_allows_into_denies() {
    for replace in [false, true] {
        let scratch = Scratch::new();
        let (hook, _state, token) = start(&scratch);
        let mut allowed = hook_request(&scratch.workspace(), "ls");
        allowed.session_token = token;
        assert_eq!(ask(&hook.socket, &allowed).effect, Effect::Allow);
        let db = scratch.0.join("data").join(AUDIT_FILE);
        std::fs::remove_file(&db).unwrap();
        if replace {
            std::fs::write(&db, "").unwrap();
        }
        let resp = ask(&hook.socket, &allowed);
        assert_eq!(
            (resp.effect, resp.reason.as_str()),
            (Effect::Deny, "audit log unavailable"),
            "replace: {replace}"
        );
    }
}
