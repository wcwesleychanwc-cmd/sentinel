//! The three approval commands as plain functions, so tests need no webview. The Rust backend decides;
//! the frontend only asks. Every failure is an `ErrorEnvelope` whose message never echoes the input.

use std::sync::Arc;

use sentinel_ipc::Authorizer;
use sentinel_sessions::ApprovalError;
use sentinel_types::{
    AppStatus, ApprovalRequest, ApprovalStatus, ErrorCode, ErrorEnvelope, ListApprovalsRequest,
    Resolution, ResolveApprovalRequest,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Newest resolved or expired approvals kept in a listing. Pending ones are never dropped.
pub const HISTORY_LIMIT: usize = 50;

pub struct AppState {
    /// `None` when the hook server is not running: approval commands then fail closed.
    authorizer: Option<Arc<Authorizer>>,
}

pub fn envelope(code: ErrorCode, message: &str) -> ErrorEnvelope {
    ErrorEnvelope {
        code,
        message: message.to_owned(),
        details: None,
    }
}

fn parse<T: DeserializeOwned>(request: Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(request)
        .map_err(|_| envelope(ErrorCode::InvalidArgument, "Invalid request."))
}

impl AppState {
    pub fn new(authorizer: Option<Arc<Authorizer>>) -> Self {
        Self { authorizer }
    }

    fn authorizer(&self) -> Result<&Authorizer, ErrorEnvelope> {
        self.authorizer.as_deref().ok_or_else(|| {
            envelope(
                ErrorCode::TransportUnavailable,
                "Approvals are not available: the hook server is not running.",
            )
        })
    }

    pub fn get_app_status(&self) -> AppStatus {
        sentinel_core::app_status_now()
    }

    /// Pending approvals plus the newest `HISTORY_LIMIT` that are no longer pending, oldest first.
    pub fn list_approvals(&self, request: Value) -> Result<Vec<ApprovalRequest>, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let filter: ListApprovalsRequest = parse(request)?;
        let all = authorizer.list_approvals(&filter);
        let mut skip = all
            .iter()
            .filter(|a| a.status != ApprovalStatus::Pending)
            .count()
            .saturating_sub(HISTORY_LIMIT);
        Ok(all
            .into_iter()
            .filter(|a| {
                if a.status == ApprovalStatus::Pending || skip == 0 {
                    return true;
                }
                skip -= 1;
                false
            })
            .collect())
    }

    pub fn resolve_approval(&self, request: Value) -> Result<ApprovalRequest, ErrorEnvelope> {
        let authorizer = self.authorizer()?;
        let req: ResolveApprovalRequest = parse(request)?;
        authorizer
            .resolve_approval_request(&req.approval_id, req.resolution == Resolution::Approve)
            .map_err(map_error)
    }
}

fn map_error(e: ApprovalError) -> ErrorEnvelope {
    match e {
        ApprovalError::NotFound => envelope(ErrorCode::NotFound, "Approval not found."),
        ApprovalError::NotPending | ApprovalError::Duplicate => {
            envelope(ErrorCode::Conflict, "Approval is already resolved.")
        }
        ApprovalError::Expired => envelope(ErrorCode::ApprovalExpired, "Approval has expired."),
        // A resolve cannot hit these unless the clock is broken. Fail closed, say nothing specific.
        ApprovalError::InvalidWindow | ApprovalError::InvalidTime => {
            envelope(ErrorCode::Internal, "Unexpected error.")
        }
    }
}
