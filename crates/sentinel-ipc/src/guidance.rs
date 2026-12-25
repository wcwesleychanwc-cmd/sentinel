//! What a denied agent is told to do next. It goes to the agent only, never into a decision, event or report.
//! Built from fixed text and the names in the contract's enabled allow and approval rules: never the
//! requested resource, a deny rule, a file path or a rule description.

use sentinel_types::{ActionKind, Effect, PolicyRule, ReasonCode};

use crate::authorizer::Block;

/// Most names shown per list.
const MAX_NAMES: usize = 8;

pub(crate) fn guidance(
    block: Block,
    code: ReasonCode,
    kind: ActionKind,
    tool: &str,
    rules: &[PolicyRule],
) -> Option<String> {
    let file = matches!(
        kind,
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
    );
    let fixed = match (block, code) {
        (Block::AgentSettings, _) => "Do not look for another way in; tell the user.",
        (Block::Unnormalized, _) if kind == ActionKind::ShellExec => {
            "Run one plain command at a time, without &&, |, ;, >, $() or a path before the program name."
        }
        (Block::Unnormalized, _) if file => "Only files inside the project folder can be used.",
        (Block::Unnormalized, _) => return None,
        (Block::Rules, ReasonCode::ExplicitDeny)
            if kind == ActionKind::FileRead && matches!(tool, "Grep" | "Glob") =>
        {
            "Searching here could reach a protected file, so open the files you need one at a time with Read."
        }
        (Block::Rules, ReasonCode::ExplicitDeny) => {
            "The contract blocks this on purpose. Do not retry or look for a way around it. Continue without it or ask the user."
        }
        (Block::Rules, ReasonCode::NoMatchingAllow) if file => {
            "Retrying won't help. This contract does not cover that file. Continue without it or ask the user to change the contract."
        }
        (Block::Rules, ReasonCode::NoMatchingAllow) => return allowed_names(kind, rules),
        (Block::Rules, ReasonCode::Revoked) => {
            "This permission was revoked. Do not retry; ask the user if you still need it."
        }
        (Block::Rules, ReasonCode::SessionNotActive) => {
            "Nothing is allowed right now. Stop and ask the user to approve a contract in SENTINEL."
        }
        // Also the answer to an approval whose contract was replaced, where a new one is in force.
        (Block::Rules, ReasonCode::NoApprovedContract) => {
            "Try once more. If it is denied again, ask the user to check the contract in SENTINEL."
        }
        (Block::Rules, ReasonCode::ApprovalDenied) => {
            "The user said no. Do not retry; continue without it or ask them what to do."
        }
        (Block::Rules, ReasonCode::ApprovalExpired) => {
            "Nobody answered in time. Ask the user to watch SENTINEL before you try again."
        }
        (Block::Rules, _) => return None,
    };
    Some(fixed.to_owned())
}

/// What the contract does allow for a command, site or tool.
fn allowed_names(kind: ActionKind, rules: &[PolicyRule]) -> Option<String> {
    let noun = match kind {
        ActionKind::ShellExec => "commands",
        ActionKind::NetworkConnect => "sites",
        ActionKind::McpCall => "MCP tools",
        _ => return None,
    };
    // A name that a stricter rule also carries is not listed under the looser effect.
    let names = |effect: Effect, stricter: &[Effect]| {
        let has = |resource: &str, effects: &[Effect]| {
            rules.iter().any(|r| {
                r.enabled
                    && r.action_kind == kind
                    && r.resource == resource
                    && effects.contains(&r.effect)
            })
        };
        let mut out: Vec<&str> = Vec::new();
        for r in rules {
            if r.enabled
                && r.action_kind == kind
                && r.effect == effect
                && !has(&r.resource, stricter)
                && !out.contains(&r.resource.as_str())
            {
                out.push(&r.resource);
            }
        }
        out
    };
    let list = |names: &[&str]| {
        let shown = names[..names.len().min(MAX_NAMES)].join(", ");
        match names.len().saturating_sub(MAX_NAMES) {
            0 => shown,
            more => format!("{shown} and {more} more"),
        }
    };
    let allow = names(Effect::Allow, &[Effect::Deny, Effect::RequireApproval]);
    let ask = names(Effect::RequireApproval, &[Effect::Deny]);
    let mut text = "Retrying won't help.".to_owned();
    if !allow.is_empty() {
        text += &format!(" This contract allows these {noun}: {}.", list(&allow));
    } else if ask.is_empty() {
        text += &format!(" This contract allows no {noun}.");
    }
    if !ask.is_empty() {
        text += &format!(" These need the user's approval: {}.", list(&ask));
    }
    text += " For anything else, ask the user to change the contract.";
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ActionKind::{FileRead, FileWrite, McpCall, NetworkConnect, ShellExec};
    use Effect::{Allow, Deny, RequireApproval};

    fn rule(effect: Effect, action_kind: ActionKind, resource: &str, enabled: bool) -> PolicyRule {
        PolicyRule {
            id: "rul_1".into(),
            contract_id: "ctr_1".into(),
            effect,
            action_kind,
            resource: resource.into(),
            description: Some("description-never-shown".into()),
            enabled,
        }
    }

    fn miss(kind: ActionKind, rules: &[PolicyRule]) -> String {
        let code = ReasonCode::NoMatchingAllow;
        guidance(Block::Rules, code, kind, "t", rules).unwrap()
    }

    #[test]
    fn a_miss_lists_only_what_the_contract_allows_for_that_kind() {
        let rules = [
            rule(Allow, ShellExec, "cargo", true),
            rule(RequireApproval, ShellExec, "git", true),
            rule(RequireApproval, ShellExec, "npm", true),
            rule(Deny, ShellExec, "denied-program", true),
            rule(Allow, ShellExec, "disabled-program", false),
            rule(RequireApproval, ShellExec, "disabled-ask", false),
            // Also denied, so not offered.
            rule(Allow, ShellExec, "rm", true),
            rule(Deny, ShellExec, "rm", true),
            rule(Allow, NetworkConnect, "docs.rs:443", true),
            rule(Allow, FileRead, "/ws/**", true),
        ];
        assert_eq!(
            miss(ShellExec, &rules),
            "Retrying won't help. This contract allows these commands: cargo. These need the user's \
             approval: git, npm. For anything else, ask the user to change the contract."
        );
        assert_eq!(
            miss(NetworkConnect, &rules),
            "Retrying won't help. This contract allows these sites: docs.rs:443. For anything else, \
             ask the user to change the contract."
        );
        assert_eq!(
            miss(McpCall, &rules),
            "Retrying won't help. This contract allows no MCP tools. For anything else, ask the user \
             to change the contract."
        );
        for kind in [FileRead, FileWrite] {
            let text = miss(kind, &rules);
            assert!(
                text.starts_with("Retrying won't help.") && !text.contains('/'),
                "{text}"
            );
        }
    }

    #[test]
    fn only_approval_rules_and_long_lists() {
        let ask = [rule(RequireApproval, ShellExec, "git", true)];
        assert_eq!(
            miss(ShellExec, &ask),
            "Retrying won't help. These need the user's approval: git. For anything else, ask the \
             user to change the contract."
        );
        let many: Vec<PolicyRule> = (0..11)
            .map(|i| rule(Allow, ShellExec, &format!("p{i:02}"), true))
            .collect();
        let text = miss(ShellExec, &many);
        assert!(text.contains("p07 and 3 more."), "{text}");
        assert!(!text.contains("p08"), "{text}");
    }

    #[test]
    fn every_other_cause_has_its_own_fixed_sentence() {
        let rules = [rule(Allow, ShellExec, "cargo", true)];
        let text = |block, code, kind, tool| guidance(block, code, kind, tool, &rules);
        let has = |got: Option<String>, part: &str| {
            let got = got.unwrap();
            assert!(got.contains(part), "{got}");
            assert!(!got.contains("cargo"), "{got}");
        };
        let by_rules = |code| text(Block::Rules, code, ShellExec, "Bash");
        has(by_rules(ReasonCode::ExplicitDeny), "on purpose");
        has(
            text(Block::Rules, ReasonCode::ExplicitDeny, FileRead, "Read"),
            "on purpose",
        );
        for tool in ["Grep", "Glob"] {
            has(
                text(Block::Rules, ReasonCode::ExplicitDeny, FileRead, tool),
                "one at a time with Read",
            );
        }
        let unnormalized = |kind| text(Block::Unnormalized, ReasonCode::EvaluatorError, kind, "t");
        has(unnormalized(ShellExec), "one plain command");
        has(unnormalized(FileWrite), "inside the project folder");
        assert_eq!(unnormalized(NetworkConnect), None);
        has(
            text(
                Block::AgentSettings,
                ReasonCode::ExplicitDeny,
                FileWrite,
                "Write",
            ),
            "tell the user",
        );
        has(by_rules(ReasonCode::Revoked), "revoked");
        has(by_rules(ReasonCode::SessionNotActive), "approve a contract");
        has(by_rules(ReasonCode::NoApprovedContract), "Try once more.");
        has(by_rules(ReasonCode::ApprovalDenied), "The user said no.");
        has(
            by_rules(ReasonCode::ApprovalExpired),
            "Nobody answered in time.",
        );
        assert_eq!(by_rules(ReasonCode::EvaluatorError), None);
    }
}
