//! Permission diff and PermissionGraph builder for the Blast Radius view (P5-D1-01).
//!
//! The backend computes every graph value. The UI renders the result and never recomputes it.

use std::collections::{BTreeMap, BTreeSet};

use sentinel_types::{
    ActionKind, Change, Effect, ErrorEnvelope, GraphEdge, GraphNode, NodeKind, PermissionGraph,
    PolicyRule, PolicyRuleInput, Provenance, SecurityContract,
};

use crate::{contract_errors, contract_invalid};

/// Identity of an enabled rule. Effect is part of it, so an effect change is a removal plus an addition.
type RuleKey<'a> = (ActionKind, &'a str, Effect);

/// Diffs `target` against `base` (None for a full graph). Only enabled rules take part.
///
/// `target` is validated with the create gate's rules, so invalid input never yields a graph.
/// `ids` mints the graph id only. Node ids come from their content, so equal inputs give equal JSON.
pub fn calculate_permission_diff(
    base: Option<&SecurityContract>,
    target: &SecurityContract,
    ids: &mut dyn FnMut(&str) -> String,
    now: &str,
) -> Result<PermissionGraph, ErrorEnvelope> {
    let proposed: Vec<PolicyRuleInput> = target.rules.iter().map(to_input).collect();
    let errors = contract_errors(&target.agent_id, &target.name, &proposed);
    if !errors.is_empty() {
        return Err(contract_invalid(errors));
    }

    let base_keys = base.map_or_else(BTreeSet::new, |contract| enabled_keys(&contract.rules));
    let target_keys = enabled_keys(&target.rules);

    let mut nodes: BTreeMap<String, GraphNode> = BTreeMap::new();
    let mut edges = Vec::new();
    // BTreeSet union yields keys sorted by (action kind, resource, effect).
    for key in base_keys.union(&target_keys) {
        let (kind, resource, effect) = *key;
        let change = match (base_keys.contains(key), target_keys.contains(key)) {
            (true, true) => Change::Unchanged,
            (true, false) => Change::Removed,
            _ => Change::Added,
        };
        let label = action_label(kind);
        let from = format!("action:{label}");
        let to = format!("resource:{resource}");
        upsert_node(&mut nodes, &from, NodeKind::Action, label, change);
        upsert_node(&mut nodes, &to, NodeKind::Resource, resource, change);
        edges.push(GraphEdge {
            from,
            to,
            effect,
            change,
        });
    }

    Ok(PermissionGraph {
        id: ids("grf_"),
        contract_id: target.id.clone(),
        base_contract_id: base.map(|contract| contract.id.clone()),
        nodes: nodes.into_values().collect(),
        edges,
        generated_at: now.to_owned(),
        provenance: Provenance::Real,
    })
}

fn to_input(rule: &PolicyRule) -> PolicyRuleInput {
    PolicyRuleInput {
        effect: rule.effect,
        action_kind: rule.action_kind,
        resource: rule.resource.clone(),
        description: rule.description.clone(),
        enabled: rule.enabled,
    }
}

fn enabled_keys(rules: &[PolicyRule]) -> BTreeSet<RuleKey<'_>> {
    rules
        .iter()
        .filter(|rule| rule.enabled)
        .map(|rule| (rule.action_kind, rule.resource.as_str(), rule.effect))
        .collect()
}

/// Folds an edge's change into its node. Equal changes stay as they are. Mixed changes (added and removed)
/// mean the node is on both sides, so it is unchanged.
fn upsert_node(
    nodes: &mut BTreeMap<String, GraphNode>,
    id: &str,
    kind: NodeKind,
    label: &str,
    change: Change,
) {
    nodes
        .entry(id.to_owned())
        .and_modify(|node| {
            if node.change != change {
                node.change = Change::Unchanged;
            }
        })
        .or_insert_with(|| GraphNode {
            id: id.to_owned(),
            kind,
            label: label.to_owned(),
            change,
        });
}

/// Wire name of an action kind, used as the node label.
fn action_label(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::FileRead => "file_read",
        ActionKind::FileWrite => "file_write",
        ActionKind::FileDelete => "file_delete",
        ActionKind::ShellExec => "shell_exec",
        ActionKind::NetworkConnect => "network_connect",
        ActionKind::McpCall => "mcp_call",
        ActionKind::SecretAccess => "secret_access",
    }
}
