//! Evaluator tests (SEC-01, SEC-02). Synthetic fixtures only.

use sentinel_policy::{Verdict, evaluate};
use sentinel_types::*;

const SES: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const AGENT: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const CON: &str = "con_01J9Z3K8V0XQ7T5R2M4N6P8S0C";
const OTHER: &str = "xxx_01J9Z3K8V0XQ7T5R2M4N6P8S0Z";

fn req(kind: ActionKind, res: Option<&str>) -> ActionRequest {
    ActionRequest {
        id: "act_01J9Z3K8V0XQ7T5R2M4N6P8S0D".into(),
        session_id: SES.into(),
        agent_id: AGENT.into(),
        action_kind: kind,
        resource: res.unwrap_or("raw").into(),
        normalized_resource: res.map(Into::into),
        source: ActionSource::ClaudeCodeHook,
        payload_summary: None,
        requested_at: "2026-12-20T00:00:00Z".into(),
        provenance: Provenance::Simulated,
    }
}

fn session(state: SessionState) -> ProtectedSession {
    ProtectedSession {
        id: SES.into(),
        agent_id: AGENT.into(),
        contract_id: CON.into(),
        state,
        enforcement_level: EnforcementStatus::Advisory,
        platform: Platform::Macos,
        workspace_root: "/ws".into(),
        started_at: None,
        stopped_at: None,
        error: None,
        provenance: Provenance::Simulated,
    }
}

fn rule(id: &str, effect: Effect, kind: ActionKind, res: &str) -> PolicyRule {
    PolicyRule {
        id: id.into(),
        contract_id: CON.into(),
        effect,
        action_kind: kind,
        resource: res.into(),
        description: None,
        enabled: true,
    }
}

fn contract(status: ContractStatus, rules: Vec<PolicyRule>) -> SecurityContract {
    SecurityContract {
        id: CON.into(),
        agent_id: AGENT.into(),
        name: "test".into(),
        status,
        default_effect: DefaultEffect::Deny,
        intent: None,
        rules,
        approved_at: None,
        provenance: Provenance::Simulated,
        created_at: "2026-12-20T00:00:00Z".into(),
        updated_at: "2026-12-20T00:00:00Z".into(),
    }
}

fn run(r: &ActionRequest, rules: Vec<PolicyRule>) -> Verdict {
    evaluate(
        r,
        Some(&session(SessionState::Active)),
        Some(&contract(ContractStatus::Active, rules)),
    )
}

fn check(v: &Verdict, effect: Effect, code: ReasonCode, ids: &[&str]) {
    assert_eq!(v.effect, effect, "{v:?}");
    assert_eq!(v.reason_code, code, "{v:?}");
    assert_eq!(v.matched_rule_ids, ids, "{v:?}");
    assert!(!v.reason.is_empty());
}

const FR: ActionKind = ActionKind::FileRead;
const NET: ActionKind = ActionKind::NetworkConnect;

/// One rule of `kind` with `pattern` and a request for `res`: does it allow?
fn allows(kind: ActionKind, pattern: &str, res: &str) -> bool {
    let v = run(
        &req(kind, Some(res)),
        vec![rule("r", Effect::Allow, kind, pattern)],
    );
    assert!(
        matches!(
            v.reason_code,
            ReasonCode::ExplicitAllow | ReasonCode::NoMatchingAllow
        ),
        "{pattern} vs {res}: {v:?}"
    );
    v.effect == Effect::Allow
}

fn is_error(v: &Verdict) {
    check(v, Effect::Deny, ReasonCode::EvaluatorError, &[]);
}

#[test]
fn sec01_no_matching_rule_denies() {
    let r = req(FR, Some("/ws/a"));
    let v = run(&r, vec![rule("r", Effect::Allow, FR, "/ws/b")]);
    check(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
}

#[test]
fn sec01_empty_rules_denies() {
    let v = run(&req(FR, Some("/ws/a")), vec![]);
    check(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
    assert_eq!(v.contract_id.as_deref(), Some(CON));
}

#[test]
fn deny_overrides_allow() {
    let rules = vec![
        rule("a", Effect::Allow, FR, "/ws/**"),
        rule("d", Effect::Deny, FR, "/ws/a"),
    ];
    check(
        &run(&req(FR, Some("/ws/a")), rules),
        Effect::Deny,
        ReasonCode::ExplicitDeny,
        &["d"],
    );
}

#[test]
fn deny_overrides_require_approval() {
    let rules = vec![
        rule("q", Effect::RequireApproval, FR, "/ws/a"),
        rule("d", Effect::Deny, FR, "/ws/a"),
    ];
    check(
        &run(&req(FR, Some("/ws/a")), rules),
        Effect::Deny,
        ReasonCode::ExplicitDeny,
        &["d"],
    );
}

#[test]
fn require_approval_beats_allow() {
    let rules = vec![
        rule("a", Effect::Allow, FR, "/ws/a"),
        rule("q", Effect::RequireApproval, FR, "/ws/**"),
    ];
    let v = run(&req(FR, Some("/ws/a")), rules);
    check(
        &v,
        Effect::RequireApproval,
        ReasonCode::ApprovalRequired,
        &["q"],
    );
}

#[test]
fn allow_alone_allows_with_ids_in_rule_order() {
    let rules = vec![
        rule("a2", Effect::Allow, FR, "/ws/**"),
        rule("a1", Effect::Allow, FR, "/ws/a"),
    ];
    let v = run(&req(FR, Some("/ws/a")), rules);
    check(&v, Effect::Allow, ReasonCode::ExplicitAllow, &["a2", "a1"]);
    assert_eq!(v.contract_id.as_deref(), Some(CON));
}

#[test]
fn disabled_rule_ignored() {
    let mut d = rule("d", Effect::Deny, FR, "/ws/a");
    d.enabled = false;
    let rules = vec![d, rule("a", Effect::Allow, FR, "/ws/a")];
    check(
        &run(&req(FR, Some("/ws/a")), rules),
        Effect::Allow,
        ReasonCode::ExplicitAllow,
        &["a"],
    );
    // A disabled malformed rule is ignored too.
    let mut bad = rule("b", Effect::Allow, FR, "/ws/*.rs");
    bad.enabled = false;
    let v = run(&req(FR, Some("/ws/a")), vec![bad]);
    check(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
}

#[test]
fn other_action_kind_ignored() {
    let rules = vec![rule("w", Effect::Allow, ActionKind::FileWrite, "/ws/a")];
    check(
        &run(&req(FR, Some("/ws/a")), rules),
        Effect::Deny,
        ReasonCode::NoMatchingAllow,
        &[],
    );
    // A malformed pattern of another kind does not fail this request.
    let rules = vec![
        rule("s", Effect::Allow, ActionKind::ShellExec, "a/b"),
        rule("a", Effect::Allow, FR, "/ws/a"),
    ];
    check(
        &run(&req(FR, Some("/ws/a")), rules),
        Effect::Allow,
        ReasonCode::ExplicitAllow,
        &["a"],
    );
}

#[test]
fn sec02_missing_normalized_resource_fails_closed() {
    let rules = || vec![rule("a", Effect::Allow, FR, "/ws/**")];
    is_error(&run(&req(FR, None), rules()));
    is_error(&run(&req(FR, Some("")), rules()));
}

#[test]
fn sec02_malformed_request_resource_per_kind() {
    let cases: &[(ActionKind, &str)] = &[
        (FR, "ws/a"),
        (FR, "/ws/../etc/passwd"),
        (FR, "/ws/./a"),
        (FR, "/ws//a"),
        (FR, "/ws/a/"),
        (FR, "/ws/*"),
        (ActionKind::FileWrite, "relative"),
        (ActionKind::FileDelete, "/ws/**"),
        (NET, "Example.com"),
        (NET, "*.example.com"),
        (NET, "a.example.com:0"),
        (NET, "a.example.com:65536"),
        (NET, "a.example.com:+443"),
        (NET, "a..example.com"),
        (ActionKind::ShellExec, "/bin/git"),
        (ActionKind::ShellExec, "git status"),
        (ActionKind::ShellExec, "*"),
        (ActionKind::McpCall, "files/*"),
        (ActionKind::McpCall, "files"),
        (ActionKind::McpCall, "files/a/b"),
        (ActionKind::McpCall, "/read"),
        (ActionKind::SecretAccess, "a b"),
        (ActionKind::SecretAccess, "*"),
        (FR, "/ws/a\0b"),
        (ActionKind::ShellExec, "git\u{1b}"),
        (ActionKind::SecretAccess, "TOKEN\u{7f}"),
    ];
    for (kind, res) in cases {
        // A catch-all-looking rule must not rescue a malformed request.
        let pat = match *kind {
            ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete => "/**",
            NET => "*.example.com",
            ActionKind::McpCall => "files/*",
            _ => "x",
        };
        is_error(&run(
            &req(*kind, Some(res)),
            vec![rule("a", Effect::Allow, *kind, pat)],
        ));
    }
}

#[test]
fn sec02_malformed_enabled_rule_fails_whole_evaluation() {
    let rules = vec![
        rule("a", Effect::Allow, FR, "/ws/a"),
        rule("bad", Effect::Deny, FR, "/ws/*.rs"),
    ];
    is_error(&run(&req(FR, Some("/ws/a")), rules));
    // Malformed even though it could never match this request.
    let rules = vec![
        rule("a", Effect::Allow, NET, "a.example.com"),
        rule("bad", Effect::Allow, NET, "*.com"),
    ];
    is_error(&run(&req(NET, Some("a.example.com")), rules));
}

#[test]
fn sec02_foreign_contract_rule_fails_closed() {
    let mut foreign = rule("x", Effect::Deny, ActionKind::ShellExec, "git");
    foreign.contract_id = OTHER.into();
    let rules = vec![rule("a", Effect::Allow, FR, "/ws/a"), foreign.clone()];
    is_error(&run(&req(FR, Some("/ws/a")), rules));
    foreign.enabled = false;
    is_error(&run(&req(FR, Some("/ws/a")), vec![foreign]));
}

#[test]
fn session_gates() {
    let r = req(FR, Some("/ws/a"));
    let c = contract(
        ContractStatus::Active,
        vec![rule("a", Effect::Allow, FR, "/ws/**")],
    );
    let denied = |v: Verdict| {
        check(&v, Effect::Deny, ReasonCode::SessionNotActive, &[]);
        assert_eq!(v.contract_id, None);
    };
    denied(evaluate(&r, None, Some(&c)));
    for st in [
        SessionState::Created,
        SessionState::Starting,
        SessionState::Stopping,
        SessionState::Stopped,
        SessionState::Failed,
    ] {
        denied(evaluate(&r, Some(&session(st)), Some(&c)));
    }
    let mut s = session(SessionState::Active);
    s.id = OTHER.into();
    denied(evaluate(&r, Some(&s), Some(&c)));
    let mut s = session(SessionState::Active);
    s.agent_id = OTHER.into();
    denied(evaluate(&r, Some(&s), Some(&c)));
}

#[test]
fn contract_gates() {
    let r = req(FR, Some("/ws/a"));
    let s = session(SessionState::Active);
    let rules = || vec![rule("a", Effect::Allow, FR, "/ws/**")];
    let denied = |c: Option<&SecurityContract>, code| {
        let v = evaluate(&r, Some(&s), c);
        check(&v, Effect::Deny, code, &[]);
        assert_eq!(v.contract_id, None);
    };
    denied(None, ReasonCode::NoApprovedContract);
    denied(
        Some(&contract(ContractStatus::Proposed, rules())),
        ReasonCode::NoApprovedContract,
    );
    denied(
        Some(&contract(ContractStatus::Superseded, rules())),
        ReasonCode::NoApprovedContract,
    );
    denied(
        Some(&contract(ContractStatus::Revoked, rules())),
        ReasonCode::Revoked,
    );
    let mut c = contract(ContractStatus::Active, rules());
    c.agent_id = OTHER.into();
    denied(Some(&c), ReasonCode::NoApprovedContract);
    let mut c = contract(ContractStatus::Active, rules());
    c.id = OTHER.into();
    denied(Some(&c), ReasonCode::NoApprovedContract);
}

#[test]
fn files_double_star() {
    assert!(allows(FR, "/ws/src/**", "/ws/src"));
    assert!(allows(FR, "/ws/src/**", "/ws/src/a/b.rs"));
    assert!(!allows(FR, "/ws/src/**", "/ws/srcx/a"));
    assert!(!allows(FR, "/ws/src/**", "/ws"));
    assert!(allows(FR, "/**", "/"));
    assert!(allows(FR, "/**", "/any/where"));
}

#[test]
fn files_exact_and_case() {
    assert!(allows(FR, "/ws/a.rs", "/ws/a.rs"));
    assert!(!allows(FR, "/ws/a.rs", "/ws/a.rs/b"));
    assert!(!allows(FR, "/ws/A.rs", "/ws/a.rs"));
}

#[test]
fn files_malformed_patterns() {
    let bad = [
        "/ws/*.rs",
        "/ws/*",
        "/ws/**/x",
        "//**",
        "/ws//**",
        "/ws/../**",
        "ws/**",
        "",
        "/ws/",
        "/ws/a**",
        "**",
    ];
    for p in bad {
        is_error(&run(
            &req(FR, Some("/ws/a")),
            vec![rule("r", Effect::Allow, FR, p)],
        ));
    }
}

#[test]
fn network_wildcard_and_ports() {
    assert!(allows(NET, "*.example.com", "a.example.com"));
    assert!(allows(NET, "*.example.com", "a.b.example.com:443"));
    assert!(!allows(NET, "*.example.com", "example.com"));
    assert!(!allows(NET, "*.example.com", "badexample.com"));
    assert!(allows(NET, "api.example.com:443", "api.example.com:443"));
    assert!(!allows(NET, "api.example.com:443", "api.example.com:80"));
    assert!(!allows(NET, "api.example.com:443", "api.example.com"));
    assert!(allows(NET, "api.example.com", "api.example.com:80"));
    assert!(allows(NET, "*.example.com:443", "a.example.com:443"));
    assert!(!allows(NET, "*.example.com:443", "a.example.com:80"));
}

#[test]
fn network_malformed_patterns() {
    let bad = [
        "API.example.com",
        "*.com",
        "*.",
        "*example.com",
        "a.*.example.com",
        "a..com",
        "a.com:0",
        "a.com:65536",
        "a.com:+80",
        "a.com:",
        "a.com:8x",
        "",
        "a_b.com",
    ];
    for p in bad {
        is_error(&run(
            &req(NET, Some("a.example.com")),
            vec![rule("r", Effect::Allow, NET, p)],
        ));
    }
}

#[test]
fn shell_exact() {
    let k = ActionKind::ShellExec;
    assert!(allows(k, "git", "git"));
    assert!(!allows(k, "git", "git-lfs"));
    for p in ["", "/usr/bin/git", "git status", "g*"] {
        is_error(&run(
            &req(k, Some("git")),
            vec![rule("r", Effect::Allow, k, p)],
        ));
    }
}

#[test]
fn mcp_server_wildcard() {
    let k = ActionKind::McpCall;
    assert!(allows(k, "files/*", "files/read_file"));
    assert!(!allows(k, "files/*", "filesx/read_file"));
    assert!(allows(k, "files/read_file", "files/read_file"));
    assert!(!allows(k, "files/read_file", "files/write_file"));
    for p in [
        "files",
        "/x",
        "files/",
        "*/x",
        "files/a*",
        "files/a/b",
        "fi les/x",
        "*",
    ] {
        is_error(&run(
            &req(k, Some("files/read_file")),
            vec![rule("r", Effect::Allow, k, p)],
        ));
    }
}

#[test]
fn secret_exact() {
    let k = ActionKind::SecretAccess;
    assert!(allows(k, "API_TOKEN", "API_TOKEN"));
    assert!(!allows(k, "API_TOKEN", "API_TOKEN2"));
    assert!(!allows(k, "API_TOKEN", "api_token"));
    for p in ["", "API*", "A B"] {
        is_error(&run(
            &req(k, Some("API_TOKEN")),
            vec![rule("r", Effect::Allow, k, p)],
        ));
    }
}

#[test]
fn verdict_text_never_leaks_resource() {
    let v = run(&req(FR, Some("/ws/secret-name")), vec![]);
    assert!(!v.reason.contains("secret-name"));
}

#[test]
fn deterministic_over_1000_runs() {
    let r = req(NET, Some("a.b.example.com:443"));
    let rules = vec![
        rule("a", Effect::Allow, NET, "*.example.com"),
        rule("q", Effect::RequireApproval, NET, "a.b.example.com:443"),
    ];
    let first = run(&r, rules.clone());
    for _ in 0..1000 {
        assert_eq!(run(&r, rules.clone()), first);
    }
}
