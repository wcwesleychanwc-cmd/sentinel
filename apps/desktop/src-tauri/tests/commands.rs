//! The approval commands against a real `Authorizer`, without a socket or a webview. Synthetic data only.
#![cfg(unix)]

mod common;

use common::*;
use sentinel_desktop::{AppState, HISTORY_LIMIT};
use sentinel_types::{ApprovalStatus, Effect, ErrorCode, Provenance};
use serde_json::json;

fn state(scratch: &Scratch, window: u32) -> (AppState, std::sync::Arc<sentinel_ipc::Authorizer>) {
    let authorizer = scratch.authorizer(window);
    (AppState::new(Some(authorizer.clone())), authorizer)
}

#[test]
fn list_empty() {
    let scratch = Scratch::new();
    let (state, _) = state(&scratch, 30);
    assert!(state.list_approvals(json!({})).unwrap().is_empty());
}

#[test]
fn waiting_hook_request_shows_one_simulated_pending_approval() {
    let scratch = Scratch::new();
    let (state, authorizer) = state(&scratch, 30);
    let hook = spawn_hook(&authorizer, &scratch.workspace(), "git status");
    let approval = wait_pending(&state);
    assert_eq!(approval.status, ApprovalStatus::Pending);
    assert_eq!(approval.provenance, Provenance::Simulated);
    assert_eq!(state.list_approvals(json!({})).unwrap().len(), 1);
    // Filters: another session or another status matches nothing.
    assert!(
        state
            .list_approvals(json!({ "sessionId": "ses_other" }))
            .unwrap()
            .is_empty()
    );
    assert!(
        state
            .list_approvals(json!({ "status": "approved" }))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        state
            .list_approvals(json!({ "sessionId": approval.session_id }))
            .unwrap()
            .len(),
        1
    );
    state
        .resolve_approval(json!({ "approvalId": approval.id, "resolution": "deny" }))
        .unwrap();
    hook.join().unwrap();
}

#[test]
fn approve_allows_the_hook_and_returns_approved() {
    let scratch = Scratch::new();
    let (state, authorizer) = state(&scratch, 30);
    let hook = spawn_hook(&authorizer, &scratch.workspace(), "git status");
    let pending = wait_pending(&state);
    let done = state
        .resolve_approval(json!({ "approvalId": pending.id, "resolution": "approve" }))
        .unwrap();
    assert_eq!(
        (done.status, done.provenance),
        (ApprovalStatus::Approved, Provenance::Simulated)
    );
    assert!(done.resolved_at.is_some());
    assert_eq!(hook.join().unwrap().effect, Effect::Allow);
    // It now shows in the resolved history, not as pending.
    let all = state.list_approvals(json!({})).unwrap();
    assert_eq!((all.len(), all[0].status), (1, ApprovalStatus::Approved));
    assert!(
        state
            .list_approvals(json!({ "status": "pending" }))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn deny_denies_the_hook_and_returns_denied() {
    let scratch = Scratch::new();
    let (state, authorizer) = state(&scratch, 30);
    let hook = spawn_hook(&authorizer, &scratch.workspace(), "git status");
    let pending = wait_pending(&state);
    let done = state
        .resolve_approval(json!({ "approvalId": pending.id, "resolution": "deny" }))
        .unwrap();
    assert_eq!(done.status, ApprovalStatus::Denied);
    assert_eq!(hook.join().unwrap().effect, Effect::Deny);
}

#[test]
fn unknown_id_is_not_found() {
    let scratch = Scratch::new();
    let (state, _) = state(&scratch, 30);
    let r = state.resolve_approval(json!({ "approvalId": "apr_nope", "resolution": "approve" }));
    assert_eq!(code(r), ErrorCode::NotFound);
}

#[test]
fn second_resolution_is_a_conflict_and_changes_nothing() {
    let scratch = Scratch::new();
    let (state, authorizer) = state(&scratch, 30);
    let hook = spawn_hook(&authorizer, &scratch.workspace(), "git status");
    let id = wait_pending(&state).id;
    state
        .resolve_approval(json!({ "approvalId": id, "resolution": "deny" }))
        .unwrap();
    let again = state.resolve_approval(json!({ "approvalId": id, "resolution": "approve" }));
    assert_eq!(code(again), ErrorCode::Conflict);
    assert_eq!(hook.join().unwrap().effect, Effect::Deny);
}

#[test]
fn late_resolution_is_approval_expired_and_the_hook_denied() {
    let scratch = Scratch::new();
    let (state, authorizer) = state(&scratch, 2);
    let hook = spawn_hook(&authorizer, &scratch.workspace(), "git status");
    assert_eq!(hook.join().unwrap().effect, Effect::Deny);
    let id = state.list_approvals(json!({})).unwrap()[0].id.clone();
    let r = state.resolve_approval(json!({ "approvalId": id, "resolution": "approve" }));
    assert_eq!(code(r), ErrorCode::ApprovalExpired);
    let all = state.list_approvals(json!({})).unwrap();
    assert_eq!(all[0].status, ApprovalStatus::Expired);
}

#[test]
fn bad_input_is_invalid_argument() {
    let scratch = Scratch::new();
    let (state, _) = state(&scratch, 30);
    for bad in [
        json!({ "approvalId": "apr_1", "resolution": "maybe" }),
        json!({ "approvalId": "apr_1" }),
        json!({ "approvalId": "apr_1", "resolution": "approve", "extra": 1 }),
        json!(null),
    ] {
        assert_eq!(
            code(state.resolve_approval(bad)),
            ErrorCode::InvalidArgument
        );
    }
    for bad in [
        json!({ "status": "bogus" }),
        json!({ "other": 1 }),
        json!(null),
    ] {
        assert_eq!(code(state.list_approvals(bad)), ErrorCode::InvalidArgument);
    }
}

#[test]
fn error_messages_never_echo_the_input() {
    let scratch = Scratch::new();
    let (state, _) = state(&scratch, 30);
    let e = state
        .resolve_approval(json!({ "approvalId": "apr_SECRET_VALUE", "resolution": "approve" }))
        .unwrap_err();
    assert!(!e.message.contains("SECRET"));
    let e = state
        .resolve_approval(json!({ "approvalId": "x", "resolution": "SECRET_VALUE" }))
        .unwrap_err();
    assert!(!e.message.contains("SECRET"));
}

#[test]
fn without_a_hook_server_approval_commands_are_transport_unavailable() {
    let state = AppState::new(None);
    assert_eq!(
        code(state.list_approvals(json!({}))),
        ErrorCode::TransportUnavailable
    );
    let r = state.resolve_approval(json!({ "approvalId": "apr_1", "resolution": "approve" }));
    assert_eq!(code(r), ErrorCode::TransportUnavailable);
    // Status still works. What it claims is checked in sentinel-core.
    assert_eq!(
        state.get_app_status().enforcement.provenance,
        Provenance::Real
    );
}

#[test]
fn history_keeps_the_newest_resolved_and_all_pending() {
    let scratch = Scratch::new();
    let (state, authorizer) = state(&scratch, 30);
    let total = HISTORY_LIMIT + 3;
    for _ in 0..total {
        let hook = spawn_hook(&authorizer, &scratch.workspace(), "git status");
        let id = wait_pending(&state).id;
        state
            .resolve_approval(json!({ "approvalId": id, "resolution": "deny" }))
            .unwrap();
        hook.join().unwrap();
    }
    let hook = spawn_hook(&authorizer, &scratch.workspace(), "git status");
    let pending = wait_pending(&state);
    let all = state.list_approvals(json!({})).unwrap();
    assert_eq!(all.len(), HISTORY_LIMIT + 1);
    assert!(all.iter().any(|a| a.id == pending.id));
    state
        .resolve_approval(json!({ "approvalId": pending.id, "resolution": "deny" }))
        .unwrap();
    hook.join().unwrap();
}

#[test]
fn folder_picker_is_available_to_the_main_window_only() {
    let capability: serde_json::Value =
        serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
    assert_eq!(capability["windows"], json!(["main"]));
    assert!(
        capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|permission| permission == "allow-choose-folder")
    );
    assert!(capability.get("remote").is_none());
    assert!(
        include_str!("../permissions/autogenerated/choose_folder.toml")
            .contains("commands.allow = [\"choose_folder\"]")
    );
}
