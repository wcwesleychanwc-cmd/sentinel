//! Contract tests for the synthetic fixtures in tests/fixtures (P1-D2-02).
//! Each file is a JSON array of one model. It must strict-parse, round-trip to the same JSON,
//! and carry only `mock` or `simulated` provenance. All values are synthetic.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use sentinel_types::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

const FIXTURES: [&str; 16] = [
    "Agent",
    "SecurityContract",
    "ActionRequest",
    "PolicyDecision",
    "ProtectedSession",
    "ApprovalRequest",
    "SecurityEvent",
    "PermissionGraph",
    "EvidenceReport",
    "AppStatus",
    "LocalModelStatus",
    "AiAccountStatus",
    "EnforcementCapabilities",
    "DrillReport",
    "OutsideContentLock",
    "RuleUsage",
];

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn load(name: &str) -> Value {
    let path = fixture_dir().join(format!("{name}.json"));
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()))
}

fn check_fixture<T>(name: &str)
where
    T: DeserializeOwned + Serialize,
{
    let original = load(name);
    let items: Vec<T> = serde_json::from_value(original.clone())
        .unwrap_or_else(|e| panic!("{name}.json does not strict-parse: {e}"));
    assert!(!items.is_empty(), "{name}.json must not be empty");
    let back = serde_json::to_value(&items).expect("fixture must re-serialize");
    assert_eq!(back, original, "{name}.json does not round-trip exactly");
}

fn check_provenance(name: &str, value: &Value, count: &mut usize) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key == "provenance" {
                    assert!(
                        matches!(child.as_str(), Some("mock" | "simulated")),
                        "{name}.json: provenance must be \"mock\" or \"simulated\", got {child}"
                    );
                    *count += 1;
                }
                check_provenance(name, child, count);
            }
        }
        Value::Array(items) => {
            for item in items {
                check_provenance(name, item, count);
            }
        }
        _ => {}
    }
}

macro_rules! fixture_test {
    ($test:ident, $ty:ident) => {
        #[test]
        fn $test() {
            check_fixture::<$ty>(stringify!($ty));
        }
    };
}

fixture_test!(agent_fixture_round_trips, Agent);
fixture_test!(security_contract_fixture_round_trips, SecurityContract);
fixture_test!(action_request_fixture_round_trips, ActionRequest);
fixture_test!(policy_decision_fixture_round_trips, PolicyDecision);
fixture_test!(protected_session_fixture_round_trips, ProtectedSession);
fixture_test!(approval_request_fixture_round_trips, ApprovalRequest);
fixture_test!(security_event_fixture_round_trips, SecurityEvent);
fixture_test!(permission_graph_fixture_round_trips, PermissionGraph);
fixture_test!(evidence_report_fixture_round_trips, EvidenceReport);
fixture_test!(app_status_fixture_round_trips, AppStatus);
fixture_test!(local_model_status_fixture_round_trips, LocalModelStatus);
fixture_test!(ai_account_status_fixture_round_trips, AiAccountStatus);
fixture_test!(
    enforcement_capabilities_fixture_round_trips,
    EnforcementCapabilities
);
fixture_test!(drill_report_fixture_round_trips, DrillReport);
fixture_test!(outside_content_lock_fixture_round_trips, OutsideContentLock);
fixture_test!(rule_usage_fixture_round_trips, RuleUsage);

#[test]
fn every_provenance_is_mock_or_simulated() {
    for name in FIXTURES {
        let mut count = 0;
        check_provenance(name, &load(name), &mut count);
        assert!(count > 0, "{name}.json has no provenance field to check");
    }
}

#[test]
fn fixture_directory_holds_exactly_the_expected_files() {
    let found: BTreeSet<String> = fs::read_dir(fixture_dir())
        .expect("tests/fixtures must exist")
        .map(|entry| {
            entry
                .expect("readable directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let expected: BTreeSet<String> = FIXTURES.iter().map(|name| format!("{name}.json")).collect();
    assert_eq!(found, expected);
}
