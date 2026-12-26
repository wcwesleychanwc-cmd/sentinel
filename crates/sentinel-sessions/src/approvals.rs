//! Approval gate for SENTINEL: pending approvals with a finite expiry, default deny. Pure in-memory and clock-free:
//! callers pass `now` as whole-second UTC RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`). No hook wait and no UI here.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::redact::redact_secrets;
use sentinel_types::{
    ActionKind, ActionRequest, ApprovalRequest, ApprovalStatus, Effect, ErrorCode,
    ListApprovalsRequest, Resolution,
};

/// Default approval window in seconds (INTERFACES.md: 2 minutes).
const DEFAULT_WINDOW_SECS: u32 = 120;
/// Maximum approval window in seconds (INTERFACES.md: 10 minutes).
const MAX_WINDOW_SECS: u32 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalError {
    NotFound,
    Duplicate,
    NotPending,
    Expired,
    InvalidWindow,
    InvalidTime,
    /// A file or network action without `normalized_resource`: the card could not name what is opened.
    MissingResource,
}

impl ApprovalError {
    /// Wire error code for this failure (INTERFACES.md error codes).
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NotFound => ErrorCode::NotFound,
            Self::Duplicate | Self::NotPending => ErrorCode::Conflict,
            Self::Expired => ErrorCode::ApprovalExpired,
            Self::InvalidWindow | Self::InvalidTime | Self::MissingResource => {
                ErrorCode::InvalidArgument
            }
        }
    }
}

/// In-memory approvals keyed by id. Approvals are never removed.
#[derive(Debug, Default)]
pub struct ApprovalQueue {
    approvals: BTreeMap<String, ApprovalRequest>,
    /// Ids whose one allowed action was consumed. ApprovalStatus has no consumed variant, so this lives here.
    used: BTreeSet<String>,
}

impl ApprovalQueue {
    /// Opens a pending approval for `action`. The window defaults to 120 seconds and must be 1 to 600.
    /// The approval inherits the action's provenance.
    /// For file and network actions `summary` shows `normalized_resource` unredacted, so it names what is
    /// really opened. Other resources are redacted best-effort with [`redact_secrets`].
    /// shortcut: summary is the action kind and resource, not plain language. Replace it with the UI copy in P3-D2-01.
    pub fn request(
        &mut self,
        approval_id: String,
        action: &ActionRequest,
        window_secs: Option<u32>,
        now: &str,
    ) -> Result<&ApprovalRequest, ApprovalError> {
        let window = window_secs.unwrap_or(DEFAULT_WINDOW_SECS);
        if !(1..=MAX_WINDOW_SECS).contains(&window) {
            return Err(ApprovalError::InvalidWindow);
        }
        let expires_at = add_secs(now, window)?;
        let summary = match action.action_kind {
            ActionKind::FileRead
            | ActionKind::FileWrite
            | ActionKind::FileDelete
            | ActionKind::NetworkConnect => action
                .normalized_resource
                .clone()
                .ok_or(ApprovalError::MissingResource)?,
            ActionKind::ShellExec | ActionKind::McpCall | ActionKind::SecretAccess => {
                let shown = redact_secrets(&action.resource);
                if shown == action.resource {
                    shown
                } else {
                    format!("{shown} (*** marks hidden text)")
                }
            }
        };
        let approval = ApprovalRequest {
            id: approval_id.clone(),
            action_id: action.id.clone(),
            session_id: action.session_id.clone(),
            summary: format!("{:?} {summary}", action.action_kind),
            status: ApprovalStatus::Pending,
            requested_at: now.to_owned(),
            expires_at,
            resolved_at: None,
            provenance: action.provenance,
        };
        // Overwriting an existing id could turn a resolved approval back into a pending one.
        match self.approvals.entry(approval_id) {
            Entry::Occupied(_) => Err(ApprovalError::Duplicate),
            Entry::Vacant(slot) => Ok(slot.insert(approval)),
        }
    }

    /// Resolves a pending approval. At or after `expiresAt` it becomes `expired` and the call fails with `Expired`.
    /// Resolving an approval that is already `expired` also fails with `Expired`. Any other resolved state gives `NotPending`.
    pub fn resolve(
        &mut self,
        id: &str,
        resolution: Resolution,
        now: &str,
    ) -> Result<&ApprovalRequest, ApprovalError> {
        parse_utc(now)?;
        let approval = self.approvals.get_mut(id).ok_or(ApprovalError::NotFound)?;
        if approval.status == ApprovalStatus::Pending && now >= approval.expires_at.as_str() {
            approval.status = ApprovalStatus::Expired;
        }
        match approval.status {
            ApprovalStatus::Pending => {}
            ApprovalStatus::Expired => return Err(ApprovalError::Expired),
            ApprovalStatus::Approved | ApprovalStatus::Denied => {
                return Err(ApprovalError::NotPending);
            }
        }
        approval.status = match resolution {
            Resolution::Approve => ApprovalStatus::Approved,
            Resolution::Deny => ApprovalStatus::Denied,
        };
        approval.resolved_at = Some(now.to_owned());
        Ok(approval)
    }

    /// Marks every pending approval past its `expiresAt` as `expired`, and returns their ids.
    /// An invalid `now` changes nothing. Pending approvals deny in `consume` either way.
    pub fn expire_due(&mut self, now: &str) -> Vec<String> {
        if parse_utc(now).is_err() {
            return Vec::new();
        }
        let mut expired = Vec::new();
        for approval in self.approvals.values_mut() {
            if approval.status == ApprovalStatus::Pending && now >= approval.expires_at.as_str() {
                approval.status = ApprovalStatus::Expired;
                expired.push(approval.id.clone());
            }
        }
        expired
    }

    /// The single decision an approval gives, for `action_id`, at `now`. Allow only when the approval is `approved`,
    /// its actionId is `action_id`, `now` is before `expiresAt`, and it has not been consumed before. Allow consumes
    /// the approval, so a second call denies. Everything else denies, including an unknown id or invalid `now`.
    pub fn consume(&mut self, id: &str, action_id: &str, now: &str) -> Effect {
        if parse_utc(now).is_err() {
            return Effect::Deny;
        }
        let Some(approval) = self.approvals.get(id) else {
            return Effect::Deny;
        };
        let expires = approval.expires_at.as_str();
        let allowed = approval.status == ApprovalStatus::Approved
            && approval.action_id == action_id
            && approval
                .resolved_at
                .as_deref()
                .is_some_and(|resolved| resolved < expires)
            && now < expires
            && !self.used.contains(id);
        if !allowed {
            return Effect::Deny;
        }
        self.used.insert(id.to_owned());
        Effect::Allow
    }

    /// Approvals matching the filter, in id order. Reports the stored status, so call `expire_due` first to show overdue pending requests as expired.
    /// shortcut: list takes no clock. Upgrade it when the backend owns the time source (P2).
    pub fn list(&self, filter: &ListApprovalsRequest) -> Vec<&ApprovalRequest> {
        self.approvals
            .values()
            .filter(|approval| filter.status.is_none_or(|status| approval.status == status))
            .filter(|approval| {
                filter
                    .session_id
                    .as_deref()
                    .is_none_or(|session_id| approval.session_id == session_id)
            })
            .collect()
    }

    /// Voids one approval that was never used, because what it approved is no longer what would run.
    pub fn cancel(&mut self, id: &str) {
        if let Some(approval) = self.approvals.get_mut(id)
            && !self.used.contains(id)
        {
            approval.status = ApprovalStatus::Expired;
        }
    }

    /// Voids every pending approval, and every approved one not yet consumed, for a session that stopped or was
    /// revoked. Returns their ids. Consumed approvals keep their status. After this, `consume` denies them.
    /// shortcut: there is no cancelled status, so these become `expired`. The action is denied either way.
    pub fn cancel_for_session(&mut self, session_id: &str) -> Vec<String> {
        let used = &self.used;
        let mut cancelled = Vec::new();
        for approval in self.approvals.values_mut() {
            let open = match approval.status {
                ApprovalStatus::Pending => true,
                ApprovalStatus::Approved => !used.contains(&approval.id),
                ApprovalStatus::Denied | ApprovalStatus::Expired => false,
            };
            if approval.session_id == session_id && open {
                approval.status = ApprovalStatus::Expired;
                cancelled.push(approval.id.clone());
            }
        }
        cancelled
    }
}

/// `now` plus `secs`, formatted as a timestamp. Fails when `now` is invalid or the result leaves years 0000 to 9999.
fn add_secs(now: &str, secs: u32) -> Result<String, ApprovalError> {
    let start = parse_utc(now)?;
    format_utc(start + i64::from(secs)).ok_or(ApprovalError::InvalidTime)
}

/// Parses `YYYY-MM-DDTHH:MM:SSZ` exactly and returns seconds since 1970-01-01T00:00:00Z.
/// Anything else is rejected, so valid timestamps compare in date order as strings.
fn parse_utc(now: &str) -> Result<i64, ApprovalError> {
    let bytes = now.as_bytes();
    let well_formed = bytes.len() == 20
        && bytes.iter().enumerate().all(|(i, &c)| match i {
            4 | 7 => c == b'-',
            10 => c == b'T',
            13 | 16 => c == b':',
            19 => c == b'Z',
            _ => c.is_ascii_digit(),
        });
    if !well_formed {
        return Err(ApprovalError::InvalidTime);
    }
    // The shape check above makes every byte ASCII, so these slices fall on character boundaries.
    let field = |range: std::ops::Range<usize>| {
        now[range]
            .parse::<i64>()
            .map_err(|_| ApprovalError::InvalidTime)
    };
    let (year, month, day) = (field(0..4)?, field(5..7)?, field(8..10)?);
    let (hour, minute, second) = (field(11..13)?, field(14..16)?, field(17..19)?);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(ApprovalError::InvalidTime),
    };
    if !(1..=days_in_month).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return Err(ApprovalError::InvalidTime);
    }
    Ok(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Formats seconds since the epoch as `YYYY-MM-DDTHH:MM:SSZ`. `None` when the year is outside 0000 to 9999.
fn format_utc(secs: i64) -> Option<String> {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    if !(0..=9999).contains(&year) {
        return None;
    }
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    ))
}

// shortcut: date arithmetic is copied from Howard Hinnant's days_from_civil and civil_from_days. Dedupe with sentinel-core once it lands on develop.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12; // March = 0
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}
