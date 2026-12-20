//! Permission diff tests for sentinel-contracts (P5-D1-01): table-driven, synthetic values only.

use sentinel_contracts::calculate_permission_diff;
use sentinel_types::{
    ActionKind, Change, ContractStatus, DefaultEffect, Effect, ErrorCode, PermissionGraph,
    PolicyRule, Provenance, SecurityContract,
};
use serde_json::Value;

const AGENT_ID: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const TARGET_ID: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const BASE_ID: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const RULE_ID: &str = "rul_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const NOW: &str = "2026-12-20T14:03:22Z";

fn synthetic_id(prefix: &str) -> String {
    format!("{prefix}00000000000000000000000001")
}

fn rule(effect: Effect, action_kind: ActionKind, resource: &str, enabled: bool) -> PolicyRule {
    PolicyRule {
        id: RULE_ID.to_owned(),
        contract_id: TARGET_ID.to_owned(),
        effect,
        action_kind,
        resource: resource.to_owned(),
        description: None,
        enabled,
    }
}

fn contract(id: &str, rules: Vec<PolicyRule>) -> SecurityContract {
    SecurityContract {
        id: id.to_owned(),
        agent_id: AGENT_ID.to_owned(),
        name: "Synthetic contract".to_owned(),
        status: ContractStatus::Proposed,
        default_effect: DefaultEffect::Deny,
        intent: None,
        proposal_source: None,
        rules,
        approved_at: None,
        provenance: Provenance::Mock,
        created_at: NOW.to_owned(),
        updated_at: NOW.to_owned(),
    }
}

fn diff(base: Option<&SecurityContract>, target: &SecurityContract) -> PermissionGraph {
    let mut ids = synthetic_id;
    calculate_permission_diff(base, target, &mut ids, NOW).expect("valid input must build a graph")
}

fn node_changes(graph: &PermissionGraph) -> Vec<(&str, Change)> {
    graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.change))
        .collect()
}

fn edge_changes(graph: &PermissionGraph) -> Vec<(&str, &str, Effect, Change)> {
    graph
        .edges
        .iter()
        .map(|edge| {
            (
                edge.from.as_str(),
                edge.to.as_str(),
                edge.effect,
                edge.change,
            )
        })
        .collect()
}

#[test]
fn no_base_marks_everything_added() {
    let target = contract(
        TARGET_ID,
        vec![
            rule(
                Effect::Allow,
                ActionKind::NetworkConnect,
                "api.example.com:443",
                true,
            ),
            rule(Effect::Allow, ActionKind::FileRead, "/ws/a", true),
        ],
    );
    let graph = diff(None, &target);

    assert_eq!(
        node_changes(&graph),
        [
            ("action:file_read", Change::Added),
            ("action:network_connect", Change::Added),
            ("resource:/ws/a", Change::Added),
            ("resource:api.example.com:443", Change::Added),
        ]
    );
    assert_eq!(
        edge_changes(&graph),
        [
            (
                "action:file_read",
                "resource:/ws/a",
                Effect::Allow,
                Change::Added
            ),
            (
                "action:network_connect",
                "resource:api.example.com:443",
                Effect::Allow,
                Change::Added
            ),
        ]
    );
    assert_eq!(graph.contract_id, TARGET_ID);
    assert_eq!(graph.base_contract_id, None);
    assert_eq!(graph.provenance, Provenance::Real);
    assert_eq!(graph.generated_at, NOW);
    assert!(graph.id.starts_with("grf_"));

    let json: Value = serde_json::to_value(&graph).expect("graph must serialize");
    assert!(
        json["baseContractId"].is_null(),
        "no base must serialize as null"
    );
}

#[test]
fn identical_rules_are_all_unchanged() {
    let rules = || {
        vec![
            rule(Effect::Allow, ActionKind::FileRead, "/ws/src/**", true),
            rule(Effect::Deny, ActionKind::FileRead, "/ws/.env", true),
        ]
    };
    let base = contract(BASE_ID, rules());
    let target = contract(TARGET_ID, rules());
    let graph = diff(Some(&base), &target);

    assert!(
        graph
            .nodes
            .iter()
            .all(|node| node.change == Change::Unchanged)
    );
    assert!(
        graph
            .edges
            .iter()
            .all(|edge| edge.change == Change::Unchanged)
    );
    assert_eq!(graph.edges.len(), 2);
    assert_eq!(graph.base_contract_id.as_deref(), Some(BASE_ID));
}

#[test]
fn one_added_and_one_removed() {
    let base = contract(
        BASE_ID,
        vec![rule(Effect::Allow, ActionKind::FileRead, "/ws/a", true)],
    );
    let target = contract(
        TARGET_ID,
        vec![rule(Effect::Allow, ActionKind::FileRead, "/ws/b", true)],
    );
    let graph = diff(Some(&base), &target);

    // The action is on both sides, so it stays unchanged even though its edges differ.
    assert_eq!(
        node_changes(&graph),
        [
            ("action:file_read", Change::Unchanged),
            ("resource:/ws/a", Change::Removed),
            ("resource:/ws/b", Change::Added),
        ]
    );
    assert_eq!(
        edge_changes(&graph),
        [
            (
                "action:file_read",
                "resource:/ws/a",
                Effect::Allow,
                Change::Removed
            ),
            (
                "action:file_read",
                "resource:/ws/b",
                Effect::Allow,
                Change::Added
            ),
        ]
    );
}

#[test]
fn effect_change_is_a_removal_plus_an_addition() {
    let base = contract(
        BASE_ID,
        vec![rule(Effect::Allow, ActionKind::FileRead, "/ws/a", true)],
    );
    let target = contract(
        TARGET_ID,
        vec![rule(Effect::Deny, ActionKind::FileRead, "/ws/a", true)],
    );
    let graph = diff(Some(&base), &target);

    assert_eq!(
        edge_changes(&graph),
        [
            (
                "action:file_read",
                "resource:/ws/a",
                Effect::Allow,
                Change::Removed
            ),
            (
                "action:file_read",
                "resource:/ws/a",
                Effect::Deny,
                Change::Added
            ),
        ]
    );
    assert_eq!(
        node_changes(&graph),
        [
            ("action:file_read", Change::Unchanged),
            ("resource:/ws/a", Change::Unchanged),
        ]
    );
}

#[test]
fn disabled_rules_are_ignored_on_both_sides() {
    let base = contract(
        BASE_ID,
        vec![
            rule(Effect::Allow, ActionKind::FileRead, "/ws/a", true),
            rule(Effect::Allow, ActionKind::FileRead, "/ws/c", false),
        ],
    );
    let target = contract(
        TARGET_ID,
        vec![
            rule(Effect::Allow, ActionKind::FileRead, "/ws/a", true),
            rule(Effect::Allow, ActionKind::FileRead, "/ws/b", false),
            rule(
                Effect::Deny,
                ActionKind::NetworkConnect,
                "api.example.com",
                false,
            ),
        ],
    );
    let graph = diff(Some(&base), &target);

    assert_eq!(
        edge_changes(&graph),
        [(
            "action:file_read",
            "resource:/ws/a",
            Effect::Allow,
            Change::Unchanged
        )]
    );
    assert_eq!(
        node_changes(&graph),
        [
            ("action:file_read", Change::Unchanged),
            ("resource:/ws/a", Change::Unchanged),
        ]
    );
}

#[test]
fn invalid_proposed_rule_returns_contract_invalid_and_no_graph() {
    let target = contract(
        TARGET_ID,
        vec![
            rule(Effect::Allow, ActionKind::FileRead, "/ws/a", true),
            rule(Effect::Allow, ActionKind::FileRead, "relative/path", true),
        ],
    );
    let mut ids = synthetic_id;
    let err = calculate_permission_diff(None, &target, &mut ids, NOW)
        .expect_err("invalid rule must not produce a graph");

    assert_eq!(err.code, ErrorCode::ContractInvalid);
    let details = err.details.expect("validation errors must carry details");
    let errors = details["errors"]
        .as_array()
        .expect("details.errors must be a list");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["path"], "rules[1].resource");
}

#[test]
fn output_is_byte_identical_across_runs_and_input_order() {
    let base = contract(
        BASE_ID,
        vec![
            rule(
                Effect::Allow,
                ActionKind::SecretAccess,
                "GITHUB_TOKEN",
                true,
            ),
            rule(Effect::Allow, ActionKind::FileRead, "/ws/old", true),
        ],
    );
    let forward = contract(
        TARGET_ID,
        vec![
            rule(Effect::Allow, ActionKind::FileRead, "/ws/src/**", true),
            rule(Effect::Deny, ActionKind::ShellExec, "rm", true),
            rule(Effect::Allow, ActionKind::McpCall, "files/*", true),
        ],
    );
    let mut reversed = forward.clone();
    reversed.rules.reverse();

    let first = serde_json::to_string(&diff(Some(&base), &forward)).expect("serialize");
    let second = serde_json::to_string(&diff(Some(&base), &forward)).expect("serialize");
    let permuted = serde_json::to_string(&diff(Some(&base), &reversed)).expect("serialize");
    assert_eq!(first, second);
    assert_eq!(first, permuted);
}

#[test]
fn same_resource_under_two_actions_shares_one_resource_node() {
    let target = contract(
        TARGET_ID,
        vec![
            rule(Effect::Allow, ActionKind::FileWrite, "/ws/a", true),
            rule(Effect::Allow, ActionKind::FileRead, "/ws/a", true),
        ],
    );
    let graph = diff(None, &target);

    let resources = graph
        .nodes
        .iter()
        .filter(|node| node.id.starts_with("resource:"))
        .count();
    assert_eq!(resources, 1);
    assert_eq!(graph.nodes.len(), 3);
    assert_eq!(graph.edges.len(), 2);
}
