//! Approval gate tests, driven through the public API. Synthetic fixtures only.

use sentinel_sessions::{ApprovalError, ApprovalQueue};
use sentinel_types::{
    ActionKind, ActionRequest, ActionSource, ApprovalStatus, Effect, ErrorCode,
    ListApprovalsRequest, Provenance, Resolution,
};

const SESSION: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const OTHER_SESSION: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const ACTION: &str = "act_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const OTHER_ACTION: &str = "act_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const APPROVAL: &str = "apr_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const APPROVAL_B: &str = "apr_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const APPROVAL_C: &str = "apr_01J9Z3K8V0XQ7T5R2M4N6P8S0C";
const T0: &str = "2026-12-20T14:03:00Z";
const EXPIRES_120: &str = "2026-12-20T14:05:00Z";

fn action(session_id: &str) -> ActionRequest {
    ActionRequest {
        id: ACTION.to_owned(),
        session_id: session_id.to_owned(),
        agent_id: "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A".to_owned(),
        action_kind: ActionKind::FileWrite,
        resource: "/synthetic/workspace/notes.txt".to_owned(),
        normalized_resource: Some("/synthetic/workspace/notes.txt".to_owned()),
        source: ActionSource::ClaudeCodeHook,
        payload_summary: None,
        requested_at: T0.to_owned(),
        provenance: Provenance::Mock,
    }
}

/// A queue with one pending approval for `SESSION`, requested at `T0` with the default window.
fn queue_with_pending() -> ApprovalQueue {
    let mut queue = ApprovalQueue::default();
    queue
        .request(APPROVAL.to_owned(), &action(SESSION), None, T0)
        .expect("synthetic request is valid");
    queue
}

fn all_filter() -> ListApprovalsRequest {
    ListApprovalsRequest {
        status: None,
        session_id: None,
    }
}

#[test]
fn default_window_is_120_seconds() {
    let mut queue = ApprovalQueue::default();
    let approval = queue
        .request(APPROVAL.to_owned(), &action(SESSION), None, T0)
        .expect("default window is valid");
    assert_eq!(approval.expires_at, EXPIRES_120);
    assert_eq!(approval.requested_at, T0);
    assert_eq!(approval.status, ApprovalStatus::Pending);
    assert_eq!(approval.action_id, ACTION);
    assert_eq!(approval.session_id, SESSION);
    assert_eq!(approval.provenance, Provenance::Mock);
    assert_eq!(approval.resolved_at, None);
}

#[test]
fn expiry_crosses_hour_day_month_year_and_leap_boundaries() {
    // Expected values come from Python datetime, not from this crate's date code.
    let cases = [
        ("2026-12-20T14:59:30Z", 120, "2026-12-20T15:01:30Z"),
        ("2026-12-20T23:59:30Z", 120, "2026-12-21T00:01:30Z"),
        ("2026-12-31T23:59:30Z", 120, "2027-01-01T00:01:30Z"),
        ("2026-12-31T23:55:00Z", 600, "2027-01-01T00:05:00Z"),
        ("2026-04-30T23:59:30Z", 120, "2026-05-01T00:01:30Z"),
        ("2027-02-28T23:59:30Z", 120, "2027-03-01T00:01:30Z"),
        ("2028-02-28T23:59:30Z", 120, "2028-02-29T00:01:30Z"),
        ("2000-02-28T23:59:30Z", 120, "2000-02-29T00:01:30Z"),
        ("2100-02-28T23:59:30Z", 120, "2100-03-01T00:01:30Z"),
    ];
    for (now, window, expected) in cases {
        let mut queue = ApprovalQueue::default();
        let approval = queue
            .request(APPROVAL.to_owned(), &action(SESSION), Some(window), now)
            .unwrap_or_else(|_| panic!("request at {now} should be valid"));
        assert_eq!(approval.expires_at, expected, "window {window} from {now}");
    }
}

#[test]
fn window_600_is_accepted_and_601_or_0_are_rejected() {
    let mut queue = ApprovalQueue::default();
    let approval = queue
        .request(APPROVAL.to_owned(), &action(SESSION), Some(600), T0)
        .expect("600 is the maximum");
    assert_eq!(approval.expires_at, "2026-12-20T14:13:00Z");

    for window in [601, 0] {
        let error = queue
            .request(APPROVAL_B.to_owned(), &action(SESSION), Some(window), T0)
            .expect_err("window outside 1..=600 must be rejected");
        assert_eq!(error, ApprovalError::InvalidWindow, "window {window}");
        assert_eq!(error.code(), ErrorCode::InvalidArgument);
    }
    assert!(
        queue
            .list(&all_filter())
            .iter()
            .all(|approval| approval.id != APPROVAL_B),
        "a rejected request must not be stored"
    );
}

#[test]
fn duplicate_approval_id_is_rejected_and_keeps_the_original() {
    let mut queue = queue_with_pending();
    queue
        .resolve(APPROVAL, Resolution::Approve, T0)
        .expect("approve");
    let error = queue
        .request(APPROVAL.to_owned(), &action(SESSION), None, T0)
        .expect_err("a reused id must not reset the approval");
    assert_eq!(error, ApprovalError::Duplicate);
    assert_eq!(error.code(), ErrorCode::Conflict);
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Allow);
}

#[test]
fn approve_before_expiry_allows() {
    let mut queue = queue_with_pending();
    let approval = queue
        .resolve(APPROVAL, Resolution::Approve, "2026-12-20T14:04:59Z")
        .expect("approve one second before expiry");
    assert_eq!(approval.status, ApprovalStatus::Approved);
    assert_eq!(
        approval.resolved_at.as_deref(),
        Some("2026-12-20T14:04:59Z")
    );
    assert_eq!(
        queue.consume(APPROVAL, ACTION, "2026-12-20T14:04:59Z"),
        Effect::Allow
    );
}

#[test]
fn approved_action_is_denied_once_its_window_has_passed() {
    let mut queue = queue_with_pending();
    queue
        .resolve(APPROVAL, Resolution::Approve, T0)
        .expect("approve");
    assert_eq!(queue.consume(APPROVAL, ACTION, EXPIRES_120), Effect::Deny);
}

#[test]
fn deny_resolves_to_denied_and_denies() {
    let mut queue = queue_with_pending();
    let approval = queue
        .resolve(APPROVAL, Resolution::Deny, T0)
        .expect("deny is a valid resolution");
    assert_eq!(approval.status, ApprovalStatus::Denied);
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Deny);
}

#[test]
fn resolve_exactly_at_expiry_is_expired_and_denied() {
    let mut queue = queue_with_pending();
    let error = queue
        .resolve(APPROVAL, Resolution::Approve, EXPIRES_120)
        .expect_err("resolution at expiresAt counts as expired");
    assert_eq!(error, ApprovalError::Expired);
    assert_eq!(error.code(), ErrorCode::ApprovalExpired);

    let stored = queue
        .list(&all_filter())
        .into_iter()
        .find(|approval| approval.id == APPROVAL)
        .expect("approval is stored");
    assert_eq!(stored.status, ApprovalStatus::Expired);
    assert_eq!(stored.resolved_at, None);
    assert_eq!(queue.consume(APPROVAL, ACTION, EXPIRES_120), Effect::Deny);
}

#[test]
fn resolve_after_expiry_is_rejected_and_stays_expired() {
    let mut queue = queue_with_pending();
    let error = queue
        .resolve(APPROVAL, Resolution::Approve, "2026-12-20T14:05:01Z")
        .expect_err("late approval must be rejected");
    assert_eq!(error, ApprovalError::Expired);

    // A later resolution is still rejected as expired, not as a double resolve.
    let error = queue
        .resolve(APPROVAL, Resolution::Approve, "2026-12-20T14:04:00Z")
        .expect_err("an expired approval stays expired");
    assert_eq!(error, ApprovalError::Expired);
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Deny);
}

#[test]
fn double_resolve_is_not_pending() {
    let mut queue = queue_with_pending();
    queue
        .resolve(APPROVAL, Resolution::Approve, T0)
        .expect("first resolution");
    let error = queue
        .resolve(APPROVAL, Resolution::Deny, T0)
        .expect_err("second resolution must fail");
    assert_eq!(error, ApprovalError::NotPending);
    assert_eq!(error.code(), ErrorCode::Conflict);
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Allow);
}

#[test]
fn unknown_id_is_not_found_and_denies() {
    let mut queue = queue_with_pending();
    let error = queue
        .resolve(APPROVAL_B, Resolution::Approve, T0)
        .expect_err("unknown id");
    assert_eq!(error, ApprovalError::NotFound);
    assert_eq!(error.code(), ErrorCode::NotFound);
    assert_eq!(queue.consume(APPROVAL_B, ACTION, T0), Effect::Deny);
}

#[test]
fn pending_approval_denies() {
    let mut queue = queue_with_pending();
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Deny);
}

#[test]
fn expire_due_expires_only_overdue_pending_approvals() {
    let mut queue = queue_with_pending();
    queue
        .request(APPROVAL_B.to_owned(), &action(SESSION), Some(600), T0)
        .expect("600 window");

    assert!(
        queue.expire_due("2026-12-20T14:04:59Z").is_empty(),
        "nothing is overdue one second before the first expiry"
    );
    assert_eq!(queue.expire_due(EXPIRES_120), vec![APPROVAL.to_owned()]);
    assert!(
        queue.expire_due(EXPIRES_120).is_empty(),
        "a second sweep changes nothing"
    );

    let pending = queue.list(&ListApprovalsRequest {
        status: Some(ApprovalStatus::Pending),
        session_id: None,
    });
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, APPROVAL_B);
    assert_eq!(queue.consume(APPROVAL, ACTION, EXPIRES_120), Effect::Deny);
}

#[test]
fn expire_due_with_malformed_now_changes_nothing() {
    let mut queue = queue_with_pending();
    assert!(queue.expire_due("2026-12-20T15:00:00+00:00").is_empty());
    let stored = queue.list(&all_filter());
    assert_eq!(stored[0].status, ApprovalStatus::Pending);
}

#[test]
fn cancel_for_session_expires_only_that_sessions_pending_approvals() {
    let mut queue = ApprovalQueue::default();
    queue
        .request(APPROVAL.to_owned(), &action(SESSION), None, T0)
        .expect("session one");
    queue
        .request(APPROVAL_B.to_owned(), &action(OTHER_SESSION), None, T0)
        .expect("session two");
    queue
        .request(APPROVAL_C.to_owned(), &action(SESSION), None, T0)
        .expect("session one again");
    queue
        .resolve(APPROVAL_C, Resolution::Deny, T0)
        .expect("deny one of them first");

    assert_eq!(
        queue.cancel_for_session(SESSION),
        vec![APPROVAL.to_owned()],
        "only the pending approval of that session is cancelled"
    );
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Deny);
    assert_eq!(queue.consume(APPROVAL_C, ACTION, T0), Effect::Deny);

    let other = queue.list(&ListApprovalsRequest {
        status: Some(ApprovalStatus::Pending),
        session_id: Some(OTHER_SESSION.to_owned()),
    });
    assert_eq!(other.len(), 1, "the other session stays pending");
    assert_eq!(other[0].id, APPROVAL_B);
}

#[test]
fn malformed_now_is_rejected_everywhere_and_denies() {
    let malformed = [
        "2026-12-20 14:03:00Z",
        "2026-12-20T14:03Z",
        "2026-12-20T14:03:00",
        "2026-12-20T14:03:00+00:00",
        "2026-12-20T14:03:00.000Z",
        "2026-12-20t14:03:00z",
        "2026-02-29T00:00:00Z",
        "2026-02-30T00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-00-01T00:00:00Z",
        "2026-12-20T24:00:00Z",
        "2026-12-20T14:60:00Z",
        "2026-12-20T14:03:60Z",
        "20261220T140300Z",
        "",
    ];
    for now in malformed {
        let mut queue = ApprovalQueue::default();
        let error = queue
            .request(APPROVAL.to_owned(), &action(SESSION), None, now)
            .expect_err(now);
        assert_eq!(error, ApprovalError::InvalidTime, "request at {now:?}");
        assert_eq!(error.code(), ErrorCode::InvalidArgument);

        let mut queue = queue_with_pending();
        assert_eq!(
            queue
                .resolve(APPROVAL, Resolution::Approve, now)
                .expect_err(now),
            ApprovalError::InvalidTime,
            "resolve at {now:?}"
        );
        assert_eq!(
            queue.consume(APPROVAL, ACTION, now),
            Effect::Deny,
            "effect at {now:?}"
        );
        assert!(queue.expire_due(now).is_empty(), "expire at {now:?}");
    }
}

#[test]
fn list_filters_by_status_and_session() {
    let mut queue = ApprovalQueue::default();
    queue
        .request(APPROVAL.to_owned(), &action(SESSION), None, T0)
        .expect("one");
    queue
        .request(APPROVAL_B.to_owned(), &action(OTHER_SESSION), None, T0)
        .expect("two");
    queue
        .resolve(APPROVAL_B, Resolution::Approve, T0)
        .expect("approve two");

    let ids = |filter: &ListApprovalsRequest| -> Vec<String> {
        queue
            .list(filter)
            .into_iter()
            .map(|approval| approval.id.clone())
            .collect()
    };
    assert_eq!(ids(&all_filter()), vec![APPROVAL, APPROVAL_B]);
    assert_eq!(
        ids(&ListApprovalsRequest {
            status: Some(ApprovalStatus::Approved),
            session_id: None,
        }),
        vec![APPROVAL_B]
    );
    assert_eq!(
        ids(&ListApprovalsRequest {
            status: None,
            session_id: Some(SESSION.to_owned()),
        }),
        vec![APPROVAL]
    );
    assert!(
        ids(&ListApprovalsRequest {
            status: Some(ApprovalStatus::Approved),
            session_id: Some(SESSION.to_owned()),
        })
        .is_empty()
    );
}

#[test]
fn second_consume_is_denied() {
    let mut queue = queue_with_pending();
    queue
        .resolve(APPROVAL, Resolution::Approve, T0)
        .expect("approve");
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Allow);
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Deny);
}

#[test]
fn wrong_action_id_denies_and_does_not_consume() {
    let mut queue = queue_with_pending();
    queue
        .resolve(APPROVAL, Resolution::Approve, T0)
        .expect("approve");
    assert_eq!(queue.consume(APPROVAL, OTHER_ACTION, T0), Effect::Deny);
    assert_eq!(
        queue.consume(APPROVAL, ACTION, T0),
        Effect::Allow,
        "a mismatched attempt must not use up the approval"
    );
}

#[test]
fn approved_then_cancelled_for_session_denies() {
    let mut queue = queue_with_pending();
    queue
        .resolve(APPROVAL, Resolution::Approve, T0)
        .expect("approve");
    assert_eq!(queue.cancel_for_session(SESSION), vec![APPROVAL.to_owned()]);
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Deny);

    let stored = queue.list(&all_filter());
    assert_eq!(stored[0].status, ApprovalStatus::Expired);
}

#[test]
fn cancel_keeps_a_consumed_approval_as_approved() {
    let mut queue = queue_with_pending();
    queue
        .resolve(APPROVAL, Resolution::Approve, T0)
        .expect("approve");
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Allow);
    assert!(queue.cancel_for_session(SESSION).is_empty());

    let stored = queue.list(&all_filter());
    assert_eq!(stored[0].status, ApprovalStatus::Approved);
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Deny);
}

#[test]
fn summary_redacts_secrets_and_keeps_the_rest() {
    let mut a = action(SESSION);
    a.action_kind = ActionKind::ShellExec;
    a.resource = "git push https://user:hunter2SYNTH@host/x --password hunter2SYNTH".to_owned();
    let mut queue = ApprovalQueue::default();
    let summary = queue
        .request(APPROVAL.to_owned(), &a, None, T0)
        .expect("valid")
        .summary
        .clone();
    assert_eq!(
        summary,
        "ShellExec git push https://user:***@host/x --password *** (*** marks hidden text)"
    );
    assert!(!summary.contains("hunter2SYNTH"));
}

#[test]
fn summary_of_a_plain_resource_is_unchanged() {
    let queue = queue_with_pending();
    let all = queue.list(&all_filter());
    assert_eq!(all[0].summary, "FileWrite /synthetic/workspace/notes.txt");
}

/// The card names what is opened, not the spelling asked for, and hides nothing in it.
#[test]
fn summary_of_a_file_or_network_action_is_the_normalized_resource() {
    for (kind, normalized) in [
        (ActionKind::FileRead, "/synthetic/ws/keys/prod.pem"),
        (ActionKind::FileWrite, "/synthetic/ws/token=abc"),
        (ActionKind::NetworkConnect, "evil.example:443"),
    ] {
        let mut a = action(SESSION);
        a.action_kind = kind;
        a.resource = "notes.txt".to_owned();
        a.normalized_resource = Some(normalized.to_owned());
        let mut queue = ApprovalQueue::default();
        let summary = &queue
            .request(APPROVAL.to_owned(), &a, None, T0)
            .expect("valid")
            .summary;
        assert_eq!(summary, &format!("{kind:?} {normalized}"));
        a.normalized_resource = None;
        assert_eq!(
            queue.request(APPROVAL_B.to_owned(), &a, None, T0),
            Err(ApprovalError::MissingResource)
        );
    }
}

#[test]
fn a_cancelled_approval_cannot_be_consumed() {
    let mut queue = queue_with_pending();
    queue
        .resolve(APPROVAL, Resolution::Approve, T0)
        .expect("approve");
    queue.cancel(APPROVAL);
    assert_eq!(queue.list(&all_filter())[0].status, ApprovalStatus::Expired);
    assert_eq!(queue.consume(APPROVAL, ACTION, T0), Effect::Deny);
}
