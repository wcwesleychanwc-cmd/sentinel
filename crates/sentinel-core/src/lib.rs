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
                .map(|&name| Capability {
                    name,
                    status: EnforcementStatus::Unsupported,
                    verified: false,
                    evidence_ref: None,
                    notes: Some("Not implemented yet".to_owned()),
                })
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
    let wsl = ["/proc/sys/kernel/osrelease", "/proc/version"]
        .iter()
        .any(|path| is_wsl(&std::fs::read_to_string(path).unwrap_or_default()));
    if wsl {
        Platform::WindowsWsl2
    } else {
        Platform::Linux
    }
}

/// True when kernel release or version text names the Microsoft WSL kernel.
#[cfg(any(target_os = "linux", test))]
fn is_wsl(kernel_text: &str) -> bool {
    let lower = kernel_text.to_ascii_lowercase();
    lower.contains("microsoft") || lower.contains("wsl")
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
    fn is_wsl_detects_microsoft_kernels() {
        assert!(is_wsl("5.15.153.1-microsoft-standard-WSL2"));
        assert!(is_wsl("Linux version 5.15.0 (gcc) #1 SMP Microsoft"));
        assert!(!is_wsl("6.8.0-generic"));
    }
}
