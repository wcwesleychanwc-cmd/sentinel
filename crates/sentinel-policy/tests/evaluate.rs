//! Evaluator tests (SEC-01, SEC-02). Synthetic fixtures only.

use sentinel_policy::{Verdict, evaluate};
use sentinel_types::*;

const SESSION: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const AGENT: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const CONTRACT: &str = "con_01J9Z3K8V0XQ7T5R2M4N6P8S0C";
const OTHER: &str = "xxx_01J9Z3K8V0XQ7T5R2M4N6P8S0Z";

fn req(kind: ActionKind, res: Option<&str>) -> ActionRequest {
    ActionRequest {
        id: "act_01J9Z3K8V0XQ7T5R2M4N6P8S0D".into(),
        session_id: SESSION.into(),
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
        id: SESSION.into(),
        agent_id: AGENT.into(),
        contract_id: CONTRACT.into(),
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
        contract_id: CONTRACT.into(),
        effect,
        action_kind: kind,
        resource: res.into(),
        description: None,
        enabled: true,
    }
}

fn contract(status: ContractStatus, rules: Vec<PolicyRule>) -> SecurityContract {
    SecurityContract {
        id: CONTRACT.into(),
        agent_id: AGENT.into(),
        name: "test".into(),
        status,
        default_effect: DefaultEffect::Deny,
        intent: None,
        proposal_source: None,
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

fn assert_verdict(v: &Verdict, effect: Effect, code: ReasonCode, ids: &[&str]) {
    assert_eq!(v.effect, effect, "{v:?}");
    assert_eq!(v.reason_code, code, "{v:?}");
    assert_eq!(v.matched_rule_ids, ids, "{v:?}");
    assert!(!v.reason.is_empty());
}

const FILE_READ: ActionKind = ActionKind::FileRead;
const NETWORK: ActionKind = ActionKind::NetworkConnect;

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

fn assert_evaluator_error(v: &Verdict) {
    assert_verdict(v, Effect::Deny, ReasonCode::EvaluatorError, &[]);
}

/// A malformed `pattern` fails the whole evaluation, even for a request that it would match.
fn rejects_pattern(kind: ActionKind, pattern: &str, sample_resource: &str) {
    assert_evaluator_error(&run(
        &req(kind, Some(sample_resource)),
        vec![rule("r", Effect::Allow, kind, pattern)],
    ));
}

#[test]
fn sec01_no_matching_rule_denies() {
    let r = req(FILE_READ, Some("/ws/a"));
    let v = run(&r, vec![rule("r", Effect::Allow, FILE_READ, "/ws/b")]);
    assert_verdict(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
}

#[test]
fn sec01_empty_rules_denies() {
    let v = run(&req(FILE_READ, Some("/ws/a")), vec![]);
    assert_verdict(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
    assert_eq!(v.contract_id.as_deref(), Some(CONTRACT));
}

#[test]
fn deny_overrides_allow() {
    let rules = vec![
        rule("a", Effect::Allow, FILE_READ, "/ws/**"),
        rule("d", Effect::Deny, FILE_READ, "/ws/a"),
    ];
    assert_verdict(
        &run(&req(FILE_READ, Some("/ws/a")), rules),
        Effect::Deny,
        ReasonCode::ExplicitDeny,
        &["d"],
    );
}

#[test]
fn deny_overrides_require_approval() {
    let rules = vec![
        rule("q", Effect::RequireApproval, FILE_READ, "/ws/a"),
        rule("d", Effect::Deny, FILE_READ, "/ws/a"),
    ];
    assert_verdict(
        &run(&req(FILE_READ, Some("/ws/a")), rules),
        Effect::Deny,
        ReasonCode::ExplicitDeny,
        &["d"],
    );
}

#[test]
fn require_approval_beats_allow() {
    let rules = vec![
        rule("a", Effect::Allow, FILE_READ, "/ws/a"),
        rule("q", Effect::RequireApproval, FILE_READ, "/ws/**"),
    ];
    let v = run(&req(FILE_READ, Some("/ws/a")), rules);
    assert_verdict(
        &v,
        Effect::RequireApproval,
        ReasonCode::ApprovalRequired,
        &["q"],
    );
}

#[test]
fn allow_alone_allows_with_ids_in_rule_order() {
    let rules = vec![
        rule("a2", Effect::Allow, FILE_READ, "/ws/**"),
        rule("a1", Effect::Allow, FILE_READ, "/ws/a"),
    ];
    let v = run(&req(FILE_READ, Some("/ws/a")), rules);
    assert_verdict(&v, Effect::Allow, ReasonCode::ExplicitAllow, &["a2", "a1"]);
    assert_eq!(v.contract_id.as_deref(), Some(CONTRACT));
}

#[test]
fn disabled_rule_ignored() {
    let mut d = rule("d", Effect::Deny, FILE_READ, "/ws/a");
    d.enabled = false;
    let rules = vec![d, rule("a", Effect::Allow, FILE_READ, "/ws/a")];
    assert_verdict(
        &run(&req(FILE_READ, Some("/ws/a")), rules),
        Effect::Allow,
        ReasonCode::ExplicitAllow,
        &["a"],
    );
    // A disabled malformed rule is ignored too.
    let mut bad = rule("b", Effect::Allow, FILE_READ, "/ws/*.rs");
    bad.enabled = false;
    let v = run(&req(FILE_READ, Some("/ws/a")), vec![bad]);
    assert_verdict(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
}

#[test]
fn sec08_revoked_allow_rule_denies_with_revoked() {
    let mut a = rule("a", Effect::Allow, FILE_READ, "/ws/a");
    a.enabled = false;
    let v = run(&req(FILE_READ, Some("/ws/a")), vec![a]);
    assert_verdict(&v, Effect::Deny, ReasonCode::Revoked, &[]);
}

#[test]
fn sec08_revoked_allow_does_not_block_another_enabled_allow() {
    let mut a = rule("a", Effect::Allow, FILE_READ, "/ws/a");
    a.enabled = false;
    let rules = vec![a, rule("b", Effect::Allow, FILE_READ, "/ws/**")];
    assert_verdict(
        &run(&req(FILE_READ, Some("/ws/a")), rules),
        Effect::Allow,
        ReasonCode::ExplicitAllow,
        &["b"],
    );
}

#[test]
fn sec08_explicit_deny_beats_revoked_allow() {
    let mut a = rule("a", Effect::Allow, FILE_READ, "/ws/a");
    a.enabled = false;
    let rules = vec![a, rule("d", Effect::Deny, FILE_READ, "/ws/a")];
    assert_verdict(
        &run(&req(FILE_READ, Some("/ws/a")), rules),
        Effect::Deny,
        ReasonCode::ExplicitDeny,
        &["d"],
    );
}

#[test]
fn disabled_allow_for_another_resource_is_still_no_matching_allow() {
    let mut a = rule("a", Effect::Allow, FILE_READ, "/ws/b");
    a.enabled = false;
    let v = run(&req(FILE_READ, Some("/ws/a")), vec![a]);
    assert_verdict(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
}

#[test]
fn other_action_kind_ignored() {
    let rules = vec![rule("w", Effect::Allow, ActionKind::FileWrite, "/ws/a")];
    assert_verdict(
        &run(&req(FILE_READ, Some("/ws/a")), rules),
        Effect::Deny,
        ReasonCode::NoMatchingAllow,
        &[],
    );
    // A malformed pattern of another kind does not fail this request.
    let rules = vec![
        rule("s", Effect::Allow, ActionKind::ShellExec, "a/b"),
        rule("a", Effect::Allow, FILE_READ, "/ws/a"),
    ];
    assert_verdict(
        &run(&req(FILE_READ, Some("/ws/a")), rules),
        Effect::Allow,
        ReasonCode::ExplicitAllow,
        &["a"],
    );
}

#[test]
fn sec02_missing_normalized_resource_fails_closed() {
    let rules = || vec![rule("a", Effect::Allow, FILE_READ, "/ws/**")];
    assert_evaluator_error(&run(&req(FILE_READ, None), rules()));
    assert_evaluator_error(&run(&req(FILE_READ, Some("")), rules()));
}

#[test]
fn sec02_malformed_request_resource_per_kind() {
    let cases: &[(ActionKind, &str)] = &[
        (FILE_READ, "ws/a"),
        (FILE_READ, "/ws/../etc/passwd"),
        (FILE_READ, "/ws/./a"),
        (FILE_READ, "/ws//a"),
        (FILE_READ, "/ws/a/"),
        (FILE_READ, "/ws/*"),
        (ActionKind::FileWrite, "relative"),
        (ActionKind::FileDelete, "/ws/**"),
        (NETWORK, "Example.com:443"),
        (NETWORK, "api.example.com"),
        (FILE_READ, "/ws/a\u{202E}gpj.exe"),
        (FILE_READ, "/ws/\u{200B}.env"),
        (NETWORK, "*.example.com"),
        (NETWORK, "a.example.com:0"),
        (NETWORK, "a.example.com:65536"),
        (NETWORK, "a.example.com:+443"),
        (NETWORK, "a..example.com"),
        (ActionKind::ShellExec, "/bin/git"),
        (ActionKind::ShellExec, "git status"),
        (ActionKind::ShellExec, "*"),
        (ActionKind::McpCall, "files/*"),
        (ActionKind::McpCall, "files"),
        (ActionKind::McpCall, "files/a/b"),
        (ActionKind::McpCall, "/read"),
        (ActionKind::SecretAccess, "a b"),
        (ActionKind::SecretAccess, "*"),
        (FILE_READ, "/ws/a\0b"),
        (ActionKind::ShellExec, "git\u{1b}"),
        (ActionKind::SecretAccess, "TOKEN\u{7f}"),
        (FILE_READ, "/ws/a?b"),
        (FILE_READ, " /ws/a"),
        (NETWORK, "-a.example.com"),
        (ActionKind::ShellExec, "git?"),
        (ActionKind::SecretAccess, "TÖKEN"),
    ];
    for (kind, res) in cases {
        // A catch-all-looking rule must not rescue a malformed request.
        let pat = match *kind {
            ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete => "/**",
            NETWORK => "*.example.com",
            ActionKind::McpCall => "files/*",
            _ => "x",
        };
        assert_evaluator_error(&run(
            &req(*kind, Some(res)),
            vec![rule("a", Effect::Allow, *kind, pat)],
        ));
    }
}

#[test]
fn sec02_malformed_enabled_rule_fails_whole_evaluation() {
    let rules = vec![
        rule("a", Effect::Allow, FILE_READ, "/ws/a"),
        rule("bad", Effect::Allow, FILE_READ, "/ws/*.rs"),
    ];
    assert_evaluator_error(&run(&req(FILE_READ, Some("/ws/a")), rules));
    // Malformed even though it could never match this request.
    let rules = vec![
        rule("a", Effect::Allow, NETWORK, "a.example.com"),
        rule("bad", Effect::Allow, NETWORK, "*.com"),
    ];
    assert_evaluator_error(&run(&req(NETWORK, Some("a.example.com:443")), rules));
}

#[test]
fn sec02_foreign_contract_rule_fails_closed() {
    let mut foreign = rule("x", Effect::Deny, ActionKind::ShellExec, "git");
    foreign.contract_id = OTHER.into();
    let rules = vec![
        rule("a", Effect::Allow, FILE_READ, "/ws/a"),
        foreign.clone(),
    ];
    assert_evaluator_error(&run(&req(FILE_READ, Some("/ws/a")), rules));
    foreign.enabled = false;
    assert_evaluator_error(&run(&req(FILE_READ, Some("/ws/a")), vec![foreign]));
}

#[test]
fn resource_length_limit_is_4096_bytes() {
    let at_limit = format!("/ws/{}", "a".repeat(4092));
    assert_eq!(at_limit.len(), 4096);
    assert!(allows(FILE_READ, "/ws/**", &at_limit));
    let over = format!("/ws/{}", "a".repeat(4093));
    assert_evaluator_error(&run(
        &req(FILE_READ, Some(&over)),
        vec![rule("r", Effect::Allow, FILE_READ, "/ws/**")],
    ));
}

#[test]
fn session_gates() {
    let r = req(FILE_READ, Some("/ws/a"));
    let c = contract(
        ContractStatus::Active,
        vec![rule("a", Effect::Allow, FILE_READ, "/ws/**")],
    );
    let denied = |v: Verdict| {
        assert_verdict(&v, Effect::Deny, ReasonCode::SessionNotActive, &[]);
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
    let r = req(FILE_READ, Some("/ws/a"));
    let s = session(SessionState::Active);
    let rules = || vec![rule("a", Effect::Allow, FILE_READ, "/ws/**")];
    let denied = |c: Option<&SecurityContract>, code| {
        let v = evaluate(&r, Some(&s), c);
        assert_verdict(&v, Effect::Deny, code, &[]);
        // Status denials identify the contract; id and agent mismatches do not.
        let identified = c.is_some_and(|c| {
            c.id == CONTRACT && c.agent_id == AGENT && c.status != ContractStatus::Active
        });
        assert_eq!(v.contract_id.as_deref(), identified.then_some(CONTRACT));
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
    assert!(allows(FILE_READ, "/ws/src/**", "/ws/src"));
    assert!(allows(FILE_READ, "/ws/src/**", "/ws/src/a/b.rs"));
    assert!(!allows(FILE_READ, "/ws/src/**", "/ws/srcx/a"));
    assert!(!allows(FILE_READ, "/ws/src/**", "/ws"));
    assert!(allows(FILE_READ, "/**", "/"));
    assert!(allows(FILE_READ, "/**", "/any/where"));
}

#[test]
fn files_exact_and_case() {
    assert!(allows(FILE_READ, "/ws/a.rs", "/ws/a.rs"));
    assert!(!allows(FILE_READ, "/ws/a.rs", "/ws/a.rs/b"));
    assert!(!allows(FILE_READ, "/ws/A.rs", "/ws/a.rs"));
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
        "/",
        "/ws/a\0",
        "/ws/a ",
        "/ws/a?b",
        "/ws/a[0]",
        "/ws/{a}",
        "/ws/a\\b",
    ];
    for p in bad {
        rejects_pattern(FILE_READ, p, "/ws/a");
    }
    // Contracts' limit is 4096 bytes; one byte over is malformed.
    rejects_pattern(FILE_READ, &format!("/ws/{}", "a".repeat(4093)), "/ws/a");
}

#[test]
fn network_wildcard_and_ports() {
    assert!(allows(NETWORK, "*.example.com", "a.example.com:443"));
    assert!(allows(NETWORK, "*.example.com", "a.b.example.com:443"));
    assert!(!allows(NETWORK, "*.example.com", "example.com:443"));
    assert!(!allows(NETWORK, "*.example.com", "badexample.com:443"));
    assert!(allows(
        NETWORK,
        "api.example.com:443",
        "api.example.com:443"
    ));
    assert!(!allows(
        NETWORK,
        "api.example.com:443",
        "api.example.com:80"
    ));
    assert!(allows(NETWORK, "api.example.com", "api.example.com:80"));
    assert!(allows(NETWORK, "*.example.com:443", "a.example.com:443"));
    assert!(!allows(NETWORK, "*.example.com:443", "a.example.com:80"));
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
        "-a.example.com",
        "a-.example.com",
        "*.0.0.1",
        "*.0.1",
    ];
    for p in bad {
        rejects_pattern(NETWORK, p, "a.example.com:443");
    }
    rejects_pattern(
        NETWORK,
        &format!("{}.example.com", "a".repeat(64)),
        "a.example.com:443",
    );
    rejects_pattern(
        NETWORK,
        &format!("{0}.{0}.{0}.{1}", "a".repeat(63), "a".repeat(62)),
        "a.example.com:443",
    );
}

#[test]
fn network_length_limits_are_inclusive() {
    let label63 = format!("{}.example.com", "a".repeat(63));
    assert!(allows(NETWORK, &label63, &format!("{label63}:443")));
    let host253 = format!("{0}.{0}.{0}.{1}", "a".repeat(63), "a".repeat(61));
    assert!(allows(NETWORK, &host253, &format!("{host253}:443")));
}

#[test]
fn shell_exact() {
    let k = ActionKind::ShellExec;
    assert!(allows(k, "git", "git"));
    assert!(!allows(k, "git", "git-lfs"));
    for p in [
        "",
        "/usr/bin/git",
        "git status",
        "g*",
        "..",
        "git?",
        "git\u{1b}",
        "gît",
    ] {
        rejects_pattern(k, p, "git");
    }
    // Contracts' limit is 255 bytes for program and secret names.
    rejects_pattern(k, &"a".repeat(256), "git");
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
        "fi+les/x",
        "files/a+b",
        "files/..",
    ] {
        rejects_pattern(k, p, "files/read_file");
    }
    // Contracts' limit is 128 bytes for each of server and tool.
    rejects_pattern(k, &format!("{}/x", "a".repeat(129)), "files/read_file");
}

#[test]
fn secret_exact() {
    let k = ActionKind::SecretAccess;
    assert!(allows(k, "API_TOKEN", "API_TOKEN"));
    assert!(!allows(k, "API_TOKEN", "API_TOKEN2"));
    assert!(!allows(k, "API_TOKEN", "api_token"));
    for p in ["", "API*", "A B", "TÖKEN", "..", "A+B"] {
        rejects_pattern(k, p, "API_TOKEN");
    }
    rejects_pattern(k, &"a".repeat(256), "API_TOKEN");
}

#[test]
fn verdict_text_never_leaks_resource() {
    let v = run(&req(FILE_READ, Some("/ws/secret-name")), vec![]);
    assert!(!v.reason.contains("secret-name"));
}

#[test]
fn evaluation_is_deterministic() {
    let r = req(NETWORK, Some("a.b.example.com:443"));
    let rules = vec![
        rule("a", Effect::Allow, NETWORK, "*.example.com"),
        rule("q", Effect::RequireApproval, NETWORK, "a.b.example.com:443"),
    ];
    assert_eq!(run(&r, rules.clone()), run(&r, rules));
}

const P: &str = "/Users/u/.ssh/**";

fn deny_ssh_rules(effect: Effect) -> Vec<PolicyRule> {
    vec![
        rule("a", Effect::Allow, FILE_READ, "/Users/u/**"),
        rule("d", effect, FILE_READ, P),
    ]
}

#[test]
fn m1_case_difference_denied_on_files() {
    let v = run(
        &req(FILE_READ, Some("/Users/u/.SSH/id_rsa")),
        deny_ssh_rules(Effect::Deny),
    );
    assert_verdict(&v, Effect::Deny, ReasonCode::ExplicitDeny, &["d"]);
}

#[test]
fn non_ascii_file_path_denied_not_allowed_by_long_s() {
    let v = run(
        &req(FILE_READ, Some("/Users/u/.\u{17f}sh/id_rsa")),
        deny_ssh_rules(Effect::Deny),
    );
    assert_evaluator_error(&v);
    let v = run(
        &req(FILE_READ, Some("/Users/u/ok/file")),
        deny_ssh_rules(Effect::Deny),
    );
    assert_eq!(v.effect, Effect::Allow);
}

#[test]
fn search_root_hits_deny_and_approval_rules_below_it() {
    for (effect, code) in [
        (Effect::Deny, ReasonCode::ExplicitDeny),
        (Effect::RequireApproval, ReasonCode::ApprovalRequired),
    ] {
        for root in ["/ws", "/"] {
            let rules = vec![
                rule("a", Effect::Allow, FILE_READ, "/**"),
                rule("d", effect, FILE_READ, "/ws/secrets/**"),
            ];
            let v = run(&req(FILE_READ, Some(root)), rules);
            assert_verdict(&v, effect, code, &["d"]);
        }
    }
    let rules = vec![
        rule("a", Effect::Allow, FILE_READ, "/ws/**"),
        rule("d", Effect::Deny, FILE_READ, "/ws/secrets/**"),
    ];
    let v = run(&req(FILE_READ, Some("/ws/src")), rules);
    assert_verdict(&v, Effect::Allow, ReasonCode::ExplicitAllow, &["a"]);
}

#[test]
fn search_root_hits_deny_and_approval_glob_rules_by_literal_prefix() {
    for (effect, code) in [
        (Effect::Deny, ReasonCode::ExplicitDeny),
        (Effect::RequireApproval, ReasonCode::ApprovalRequired),
    ] {
        for (root, glob) in [
            ("/ws", "/ws/**/.env"),
            ("/ws", "/ws/a*/x"),
            ("/", "/ws/**/.env"),
            ("/ws", "/WS/**/.env"),
        ] {
            let rules = vec![
                rule("a", Effect::Allow, FILE_READ, "/**"),
                rule("d", effect, FILE_READ, glob),
            ];
            let v = run(&req(FILE_READ, Some(root)), rules);
            assert_verdict(&v, effect, code, &["d"]);
        }
    }
    // A root elsewhere is not hit, and neither is a plain file under the prefix.
    for root in ["/other", "/ws2", "/ws/src/main.rs"] {
        let rules = vec![
            rule("a", Effect::Allow, FILE_READ, "/**"),
            rule("d", Effect::Deny, FILE_READ, "/ws/**/.env"),
        ];
        let v = run(&req(FILE_READ, Some(root)), rules);
        assert_verdict(&v, Effect::Allow, ReasonCode::ExplicitAllow, &["a"]);
    }
}

#[test]
fn allow_rule_with_glob_fails_closed() {
    let rules = vec![rule("a", Effect::Allow, FILE_READ, "/ws/**/x")];
    let v = run(&req(FILE_READ, Some("/ws/a/x")), rules);
    assert_evaluator_error(&v);
}

#[test]
fn m1_nfd_vs_nfc_denied_on_files() {
    let nfd = "/ws/cafe\u{301}/x";
    let rules = vec![
        rule("a", Effect::Allow, FILE_READ, "/ws/**"),
        rule("d", Effect::Deny, FILE_READ, "/ws/caf\u{e9}/**"),
    ];
    let v = run(&req(FILE_READ, Some(nfd)), rules);
    // Non-ASCII file paths are denied outright until the P4-D1-01 normalizer.
    assert_evaluator_error(&v);
}

#[test]
fn m1_case_difference_requires_approval() {
    let v = run(
        &req(FILE_READ, Some("/Users/u/.SSH/id_rsa")),
        deny_ssh_rules(Effect::RequireApproval),
    );
    assert_verdict(
        &v,
        Effect::RequireApproval,
        ReasonCode::ApprovalRequired,
        &["d"],
    );
}

#[test]
fn m1_allow_stays_byte_exact() {
    let v = run(
        &req(FILE_READ, Some("/ws/A.rs")),
        vec![rule("a", Effect::Allow, FILE_READ, "/ws/a.rs")],
    );
    assert_verdict(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
}

#[test]
fn m1_fold_is_files_only() {
    let k = ActionKind::ShellExec;
    let v = run(
        &req(k, Some("GIT")),
        vec![rule("d", Effect::Deny, k, "git")],
    );
    assert_verdict(&v, Effect::Deny, ReasonCode::NoMatchingAllow, &[]);
}

#[test]
fn m2_network_request_needs_port() {
    let allow = vec![rule("a", Effect::Allow, NETWORK, "api.example.com")];
    assert_evaluator_error(&run(&req(NETWORK, Some("api.example.com")), allow.clone()));
    let v = run(&req(NETWORK, Some("api.example.com:443")), allow);
    assert_verdict(&v, Effect::Allow, ReasonCode::ExplicitAllow, &["a"]);
    let rules = vec![
        rule("a", Effect::Allow, NETWORK, "api.example.com"),
        rule("d", Effect::Deny, NETWORK, "api.example.com:443"),
    ];
    let v = run(&req(NETWORK, Some("api.example.com:443")), rules);
    assert_verdict(&v, Effect::Deny, ReasonCode::ExplicitDeny, &["d"]);
}

#[test]
fn l1_real_request_needs_real_session_and_contract() {
    let mut r = req(FILE_READ, Some("/ws/a"));
    r.provenance = Provenance::Real;
    let rules = || vec![rule("a", Effect::Allow, FILE_READ, "/ws/**")];
    let mut s = session(SessionState::Active);
    let mut c = contract(ContractStatus::Active, rules());
    // Simulated session and contract.
    let v = evaluate(&r, Some(&s), Some(&c));
    assert_evaluator_error(&v);
    assert_eq!(v.contract_id.as_deref(), Some(CONTRACT));
    // Real session, simulated contract.
    s.provenance = Provenance::Real;
    assert_evaluator_error(&evaluate(&r, Some(&s), Some(&c)));
    // Simulated session, real contract.
    c.provenance = Provenance::Real;
    s.provenance = Provenance::Simulated;
    assert_evaluator_error(&evaluate(&r, Some(&s), Some(&c)));
    // All real: allowed.
    s.provenance = Provenance::Real;
    assert_verdict(
        &evaluate(&r, Some(&s), Some(&c)),
        Effect::Allow,
        ReasonCode::ExplicitAllow,
        &["a"],
    );
}

#[test]
fn unicode_format_characters_rejected() {
    // sec02 cases cover requests; here a pattern with a format character fails the evaluation.
    rejects_pattern(FILE_READ, "/ws/\u{200B}.env", "/ws/a");
    rejects_pattern(FILE_READ, "/ws/a\u{202E}gpj.exe", "/ws/a");
    for c in ['\u{AD}', '\u{200F}', '\u{2060}', '\u{2069}', '\u{FEFF}'] {
        let res = format!("/ws/a{c}b");
        assert_evaluator_error(&run(
            &req(FILE_READ, Some(&res)),
            vec![rule("a", Effect::Allow, FILE_READ, "/**")],
        ));
    }
}

const DENY: Effect = Effect::Deny;

#[test]
fn deny_glob_blocks_nested_secret_files_despite_allow() {
    let rules = || {
        vec![
            rule("a", Effect::Allow, FILE_READ, "/ws/**"),
            rule("d1", DENY, FILE_READ, "/ws/**/.env"),
            rule("d2", DENY, FILE_READ, "/ws/**/*.pem"),
        ]
    };
    for (res, id) in [
        ("/ws/.env", "d1"),
        ("/ws/a/b/.env", "d1"),
        ("/ws/k.pem", "d2"),
        ("/ws/a/.pem", "d2"),
    ] {
        let v = run(&req(FILE_READ, Some(res)), rules());
        assert_verdict(&v, DENY, ReasonCode::ExplicitDeny, &[id]);
    }
    for res in ["/ws/.envx", "/ws/a/k.pemx", "/ws/a/b"] {
        let v = run(&req(FILE_READ, Some(res)), rules());
        assert_verdict(&v, Effect::Allow, ReasonCode::ExplicitAllow, &["a"]);
    }
}

#[test]
fn deny_glob_star_never_crosses_slash_and_is_folded() {
    let rules = vec![
        rule("a", Effect::Allow, FILE_READ, "/ws/**"),
        rule("d", DENY, FILE_READ, "/ws/*.pem"),
    ];
    let v = run(&req(FILE_READ, Some("/ws/a/k.pem")), rules.clone());
    assert_verdict(&v, Effect::Allow, ReasonCode::ExplicitAllow, &["a"]);
    let v = run(&req(FILE_READ, Some("/WS/K.PEM")), rules);
    assert_verdict(&v, DENY, ReasonCode::ExplicitDeny, &["d"]);
}

#[test]
fn approval_glob_requires_approval() {
    let rules = vec![
        rule("a", Effect::Allow, FILE_READ, "/ws/**"),
        rule("r", Effect::RequireApproval, FILE_READ, "/ws/**/id_*"),
    ];
    let v = run(&req(FILE_READ, Some("/ws/x/id_rsa")), rules);
    assert_verdict(
        &v,
        Effect::RequireApproval,
        ReasonCode::ApprovalRequired,
        &["r"],
    );
}

#[test]
fn allow_glob_is_malformed_and_fails_closed() {
    for pattern in ["/ws/**/.env", "/ws/*.rs", "/ws/a*"] {
        rejects_pattern(FILE_READ, pattern, "/ws/.env");
    }
}

#[test]
fn glob_pattern_limits_fail_closed() {
    for pattern in ["/**/**/**/**/**", "/ws/a*b*c*d*e*f", "/ws/?", "/ws/[a]"] {
        let rules = vec![rule("d", DENY, FILE_READ, pattern)];
        assert_evaluator_error(&run(&req(FILE_READ, Some("/ws/a")), rules));
    }
}
