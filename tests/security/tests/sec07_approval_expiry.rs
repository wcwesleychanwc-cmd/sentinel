//! SEC-07 (threats T12, T21): a pending approval expires to a deny, and a late `resolve_approval`
//! returns `approval_expired`. Runs the real hook against a real `Authorizer` with a 3 second window.
//!
//! Deeper tests: `crates/sentinel-sessions/tests/approvals.rs` (`resolve_after_expiry_is_rejected_and_stays_expired`,
//! `resolve_exactly_at_expiry_is_expired_and_denied`, `window_600_is_accepted_and_601_or_0_are_rejected`),
//! `crates/sentinel-ipc/src/authorizer.rs` (`no_decision_expires_to_deny_and_late_resolution_is_rejected`).
#![cfg(unix)]

mod common;

use std::time::{Duration, Instant};

use common::*;
use sentinel_sessions::ApprovalError;
use sentinel_types::ErrorCode;
use serde_json::json;

/// SEC-07 / T12: no decision within the window denies; the late resolve is `approval_expired`.
#[test]
fn sec07_expiry_denies_and_late_resolve_is_expired() {
    let fx = Fx::with(Setup {
        window_secs: 3,
        ..Setup::default()
    });
    let t = Instant::now();
    let (o, id) = std::thread::scope(|s| {
        let h = s.spawn(|| fx.call("Bash", json!({"command": "git status"})));
        let id = loop {
            if let Some(p) = fx.auth.pending_approvals().into_iter().next() {
                break p.id;
            }
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        };
        (h.join().unwrap(), id)
    });
    assert_denied(&o, "expired approval");
    assert!(o.stderr.contains("Approval expired."), "{o:?}");
    // Expiry timestamps have one second resolution, so the window can end a little early.
    assert!(t.elapsed() < Duration::from_secs(15), "{:?}", t.elapsed());
    assert!(fx.auth.pending_approvals().is_empty());

    for approve in [true, false] {
        let err = fx.auth.resolve_approval(&id, approve).unwrap_err();
        assert_eq!(err, ApprovalError::Expired);
        assert_eq!(
            serde_json::to_value(err.code()).unwrap(),
            json!("approval_expired")
        );
        assert_eq!(err.code(), ErrorCode::ApprovalExpired);
    }
}

/// SEC-07 / T12: an explicit deny is a deny, not an expiry; and the late resolve after it is not an approve.
#[test]
fn sec07_explicit_deny_denies_and_cannot_be_flipped() {
    let fx = Fx::with(Setup {
        window_secs: 20,
        ..Setup::default()
    });
    let stdin = fx.stdin("Bash", json!({"command": "git status"}));
    let (sock, token) = (fx.sock.clone(), TOKEN.to_owned());
    let h = std::thread::spawn(move || run_hook_raw(&stdin, Some(&sock), Some(&token), 30_000));
    let t = Instant::now();
    let id = loop {
        if let Some(p) = fx.auth.pending_approvals().into_iter().next() {
            break p.id;
        }
        assert!(t.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    };
    fx.auth.resolve_approval(&id, false).unwrap();
    let o = h.join().unwrap();
    assert_denied(&o, "denied approval");
    assert!(o.stderr.contains("Approval was denied."), "{o:?}");
    assert_eq!(
        fx.auth.resolve_approval(&id, true),
        Err(ApprovalError::NotPending)
    );
}

/// SEC-07 / T21: an unknown approval id is not found, and does not create an approval.
#[test]
fn sec07_unknown_approval_id_is_not_found() {
    let fx = Fx::new();
    assert_eq!(
        fx.auth.resolve_approval("apr_missing", true),
        Err(ApprovalError::NotFound)
    );
    assert!(fx.auth.pending_approvals().is_empty());
}
