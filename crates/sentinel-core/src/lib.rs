//! SENTINEL core: app status reporting for the `get_app_status` contract (INTERFACES.md).
//!
//! Nothing is enforced yet: every capability reports `Unsupported` and is never verified.

use std::time::{SystemTime, UNIX_EPOCH};

use sentinel_types::{
    AppStatus, Capability, CapabilityName, EnforcementCapabilities, EnforcementStatus,
    LocalModelProvider, LocalModelState, LocalModelStatus, ModelAuthority, Platform, Provenance,
    SCHEMA_VERSION,
};

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
compile_error!("unsupported target OS");

/// Latest timestamp that still formats as a 4-digit year: 9999-12-31T23:59:59Z.
const MAX_RFC3339_SECS: u64 = 253_402_300_799;

const ALL_CAPABILITIES: [CapabilityName; 6] = [
    CapabilityName::ActionAuthorization,
    CapabilityName::FileAccessControl,
    CapabilityName::NetworkEgressControl,
    CapabilityName::ProcessIsolation,
    CapabilityName::EnvSecretScrubbing,
    CapabilityName::ApprovalGate,
];

/// Status as of the system clock. A clock before the Unix epoch reports time 0.
pub fn app_status_now() -> AppStatus {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    app_status(now)
}

pub fn app_status(now_unix_secs: u64) -> AppStatus {
    let platform = current_platform();
    AppStatus {
        schema_version: SCHEMA_VERSION.to_owned(),
        backend_version: env!("CARGO_PKG_VERSION").to_owned(),
        platform,
        enforcement: EnforcementCapabilities {
            platform,
            capabilities: ALL_CAPABILITIES
                .iter()
                .map(|&name| capability(name, platform))
                .collect(),
            provenance: Provenance::Real,
        },
        local_model: LocalModelStatus {
            provider: LocalModelProvider::Ollama,
            state: LocalModelState::Disabled,
            endpoint: "http://127.0.0.1:11434".to_owned(),
            model_name: None,
            authority: ModelAuthority::Advisory,
            last_checked_at: rfc3339_utc(now_unix_secs),
            provenance: Provenance::Real,
        },
        provenance: Provenance::Real,
    }
}

/// What this build does on `platform`. `verified` names the test that proves it.
fn capability(name: CapabilityName, platform: Platform) -> Capability {
    use CapabilityName::*;
    let (status, evidence, notes) = match (name, platform) {
        (FileAccessControl | NetworkEgressControl | ProcessIsolation, Platform::Macos) => (
            EnforcementStatus::Enforced,
            Some("tests/security/tests/sec12_os_isolation.rs"),
            "For Claude sessions that SENTINEL starts. Tried again before every start.",
        ),
        (EnvSecretScrubbing, Platform::Macos) => (
            EnforcementStatus::Enforced,
            Some("apps/desktop/src-tauri/tests/sessions.rs"),
            "For Claude sessions that SENTINEL starts.",
        ),
        (ActionAuthorization | ApprovalGate, Platform::Macos | Platform::Linux) => (
            EnforcementStatus::Advisory,
            None,
            "Claude's tool calls are checked before they run. A program Claude starts is not asked again.",
        ),
        _ => (EnforcementStatus::Unsupported, None, "Not implemented yet"),
    };
    Capability {
        name,
        status,
        verified: evidence.is_some(),
        evidence_ref: evidence.map(str::to_owned),
        notes: Some(notes.to_owned()),
    }
}

#[cfg(target_os = "macos")]
pub fn current_platform() -> Platform {
    Platform::Macos
}

#[cfg(target_os = "windows")]
pub fn current_platform() -> Platform {
    Platform::WindowsNative
}

#[cfg(target_os = "linux")]
pub fn current_platform() -> Platform {
    // An unreadable file counts as not WSL.
    let osrelease = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    match classify_osrelease(&osrelease) {
        WslKind::Wsl2 => Platform::WindowsWsl2,
        // shortcut: WSL1 reports as linux (no WSL1 Platform value, no AppStatus notes), upgrade when either exists.
        WslKind::Wsl1 | WslKind::None => Platform::Linux,
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, PartialEq, Eq)]
enum WslKind {
    None,
    Wsl1,
    Wsl2,
}

/// Classifies `/proc/sys/kernel/osrelease`. WSL1 kernels say only "Microsoft", without a WSL2 marker.
#[cfg(any(target_os = "linux", test))]
fn classify_osrelease(osrelease: &str) -> WslKind {
    let lower = osrelease.to_ascii_lowercase();
    if lower.contains("microsoft-standard") || lower.contains("wsl2") {
        WslKind::Wsl2
    } else if lower.contains("microsoft") {
        WslKind::Wsl1
    } else {
        WslKind::None
    }
}

/// Formats a Unix timestamp as `YYYY-MM-DDTHH:MM:SSZ`. Inputs past 9999-12-31 are clamped.
fn rfc3339_utc(unix_secs: u64) -> String {
    let secs = unix_secs.min(MAX_RFC3339_SECS);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (hour, minute, second) = (rem / 3_600, rem % 3_600 / 60, rem % 60);
    // Howard Hinnant's civil_from_days, with day 0 at 0000-03-01.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_utc_known_values() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(rfc3339_utc(1_798_761_600), "2027-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(1_798_761_599), "2026-12-31T23:59:59Z");
        assert_eq!(rfc3339_utc(1_835_395_200), "2028-02-29T00:00:00Z");
        assert_eq!(rfc3339_utc(MAX_RFC3339_SECS), "9999-12-31T23:59:59Z");
        assert_eq!(rfc3339_utc(u64::MAX), "9999-12-31T23:59:59Z");
    }

    #[test]
    fn all_capabilities_lists_every_variant() {
        // Exhaustive match: adding a CapabilityName variant fails to compile until it is listed here,
        // and the assertions then fail until ALL_CAPABILITIES lists it too.
        let variants = [
            CapabilityName::ActionAuthorization,
            CapabilityName::FileAccessControl,
            CapabilityName::NetworkEgressControl,
            CapabilityName::ProcessIsolation,
            CapabilityName::EnvSecretScrubbing,
            CapabilityName::ApprovalGate,
        ];
        for name in variants {
            match name {
                CapabilityName::ActionAuthorization
                | CapabilityName::FileAccessControl
                | CapabilityName::NetworkEgressControl
                | CapabilityName::ProcessIsolation
                | CapabilityName::EnvSecretScrubbing
                | CapabilityName::ApprovalGate => {}
            }
            assert!(ALL_CAPABILITIES.contains(&name), "{name:?}");
        }
        assert_eq!(ALL_CAPABILITIES.len(), variants.len());
    }

    #[test]
    fn classify_osrelease_detects_wsl_kernels() {
        assert_eq!(
            classify_osrelease("5.15.153.1-microsoft-standard-WSL2"),
            WslKind::Wsl2
        );
        assert_eq!(classify_osrelease("4.4.0-19041-Microsoft"), WslKind::Wsl1);
        assert_eq!(classify_osrelease("6.8.0-generic"), WslKind::None);
        assert_eq!(classify_osrelease("6.6.0-wsl-custom"), WslKind::None);
    }
}
