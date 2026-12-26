use sentinel_core::{app_status, current_platform};
use sentinel_types::{
    CapabilityName, EnforcementStatus, LocalModelProvider, LocalModelState, ModelAuthority,
    Provenance, SCHEMA_VERSION,
};

#[test]
fn every_capability_is_listed_once_and_only_tested_ones_are_verified() {
    let status = app_status(0);
    let expected = [
        CapabilityName::ActionAuthorization,
        CapabilityName::FileAccessControl,
        CapabilityName::NetworkEgressControl,
        CapabilityName::ProcessIsolation,
        CapabilityName::EnvSecretScrubbing,
        CapabilityName::ApprovalGate,
    ];

    let names: Vec<CapabilityName> = status
        .enforcement
        .capabilities
        .iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(names, expected);

    for cap in &status.enforcement.capabilities {
        let by_hook = matches!(
            cap.name,
            CapabilityName::ActionAuthorization | CapabilityName::ApprovalGate
        );
        // Only macOS has operating system limits.
        let limited = cfg!(target_os = "macos") && !by_hook;
        assert_eq!(cap.verified, limited, "{:?}", cap.name);
        assert_eq!(
            cap.status == EnforcementStatus::Enforced,
            limited,
            "{:?}",
            cap.name
        );
        // Evidence is a test file in this repository.
        match &cap.evidence_ref {
            Some(path) => assert!(std::path::Path::new("../..").join(path).is_file(), "{path}"),
            None => assert!(!limited, "{:?}", cap.name),
        }
        assert!(cap.notes.is_some());
    }
}

#[test]
fn app_status_reports_real_provenance_and_schema() {
    let status = app_status(1_700_000_000);
    assert_eq!(status.schema_version, SCHEMA_VERSION);
    assert_eq!(status.backend_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(status.platform, current_platform());
    assert_eq!(status.enforcement.platform, current_platform());
    assert_eq!(status.enforcement.provenance, Provenance::Real);
    assert_eq!(status.provenance, Provenance::Real);
}

#[test]
fn local_model_is_disabled_and_advisory() {
    let status = app_status(1_700_000_000);
    let model = &status.local_model;
    assert_eq!(model.provider, LocalModelProvider::Ollama);
    assert_eq!(model.state, LocalModelState::Disabled);
    assert_eq!(model.endpoint, "http://127.0.0.1:11434");
    assert_eq!(model.model_name, None);
    assert_eq!(model.authority, ModelAuthority::Advisory);
    assert_eq!(model.last_checked_at, "2023-11-14T22:13:20Z");
    assert_eq!(model.provenance, Provenance::Real);
}

#[cfg(target_os = "macos")]
#[test]
fn current_platform_is_macos_on_macos() {
    assert_eq!(current_platform(), sentinel_types::Platform::Macos);
}

#[test]
fn app_status_round_trips_through_strict_wire_types() {
    let status = sentinel_core::app_status(1_798_761_600);
    let json = serde_json::to_value(&status).unwrap();
    let back: sentinel_types::AppStatus = serde_json::from_value(json).unwrap();
    assert_eq!(back, status);
}
