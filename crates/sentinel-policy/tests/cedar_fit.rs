//! Cedar fit checks (P2-D1-01): determinism, `like` semantics and failure modes.
//! Synthetic fixtures only. This is an evidence spike, not evaluation logic.

use std::str::FromStr;

use cedar_policy::{
    Authorizer, Context, Decision, Entities, EntityUid, PolicySet, Request, Response,
};
use serde_json::{Value, json};

const PRINCIPAL: &str = r#"Agent::"a1""#;

/// Requests as (action name, File id, expected decision). Mix of allow and deny.
const REQUESTS: &[(&str, &str, Decision)] = &[
    ("file_read", "main", Decision::Allow),
    ("file_read", "lib", Decision::Allow),
    ("file_read", "generated", Decision::Allow),
    ("file_read", "key", Decision::Deny),
    ("file_read", "dotenv", Decision::Deny),
    ("file_read", "readme", Decision::Allow),
    ("file_read", "notes", Decision::Allow),
    ("file_read", "passwd", Decision::Deny),
    ("file_write", "main", Decision::Allow),
    ("file_write", "lib", Decision::Allow),
    ("file_write", "generated", Decision::Deny),
    ("file_write", "readme", Decision::Deny),
    ("file_write", "key", Decision::Deny),
    ("file_delete", "main", Decision::Deny),
    ("teleport", "main", Decision::Deny),
];

/// Policy ids come out as policy0..policy5 in source order. `PolicySet::from_str` ignores `@id`
/// annotations in 4.16.0, so none are written here.
const DETERMINISM_POLICIES: &str = r#"
permit(principal, action == Action::"file_read", resource) when { resource.path like "/ws/*" };
permit(principal, action == Action::"file_read", resource) when { resource.path like "/ws/docs/*.md" };
permit(principal, action == Action::"file_write", resource) when { resource.path like "/ws/src/*" };
forbid(principal, action, resource) when { resource.path like "/ws/secrets/*" };
forbid(principal, action, resource) when { resource.path like "*/.env" };
forbid(principal, action == Action::"file_write", resource) when { resource.path like "/ws/src/generated/*" };
"#;

fn uid(literal: &str) -> EntityUid {
    EntityUid::from_str(literal).expect("test uid literal is valid")
}

/// Principal `Agent::"a1"` plus one `File` entity per `(id, attrs)`.
fn make_entities(files: &[(&str, Value)]) -> Entities {
    let mut list = vec![json!({"uid": {"type": "Agent", "id": "a1"}, "attrs": {}, "parents": []})];
    list.extend(files.iter().map(
        |(id, attrs)| json!({"uid": {"type": "File", "id": id}, "attrs": attrs, "parents": []}),
    ));
    Entities::from_json_value(Value::Array(list), None).expect("synthetic entities parse")
}

fn policy_set(src: &str) -> PolicySet {
    PolicySet::from_str(src).expect("test policy parses")
}

fn respond(policies: &PolicySet, entities: &Entities, action: &str, file: &str) -> Response {
    let request = Request::new(
        uid(PRINCIPAL),
        uid(&format!(r#"Action::"{action}""#)),
        uid(&format!(r#"File::"{file}""#)),
        Context::empty(),
        None,
    )
    .expect("request without schema builds");
    Authorizer::new().is_authorized(&request, policies, entities)
}

/// Evaluates one `file_read` on `File::"f1"` whose `path` is `path`.
fn decide_path(policy_src: &str, path: &str) -> Response {
    let entities = make_entities(&[("f1", json!({"path": path}))]);
    respond(&policy_set(policy_src), &entities, "file_read", "f1")
}

type Outcome = (Decision, Vec<String>, usize);

fn determinism_entities() -> Entities {
    make_entities(&[
        ("main", json!({"path": "/ws/src/main.rs"})),
        ("lib", json!({"path": "/ws/src/lib/util.rs"})),
        ("generated", json!({"path": "/ws/src/generated/schema.rs"})),
        ("key", json!({"path": "/ws/secrets/key.txt"})),
        ("dotenv", json!({"path": "/ws/app/.env"})),
        ("readme", json!({"path": "/ws/docs/readme.md"})),
        ("notes", json!({"path": "/ws/docs/notes.txt"})),
        ("passwd", json!({"path": "/etc/passwd"})),
    ])
}

/// Decision, sorted determining policy ids and error count for every request in `REQUESTS`.
fn run_all(policies: &PolicySet, entities: &Entities) -> Vec<Outcome> {
    REQUESTS
        .iter()
        .map(|(action, file, _)| {
            let response = respond(policies, entities, action, file);
            let mut reasons: Vec<String> = response
                .diagnostics()
                .reason()
                .map(ToString::to_string)
                .collect();
            reasons.sort();
            let errors = response.diagnostics().errors().count();
            (response.decision(), reasons, errors)
        })
        .collect()
}

#[test]
fn deny_by_default() {
    let entities = make_entities(&[("main", json!({"path": "/ws/src/main.rs"}))]);
    let response = respond(&PolicySet::new(), &entities, "file_read", "main");
    assert_eq!(response.decision(), Decision::Deny);
    assert_eq!(response.diagnostics().reason().count(), 0);
}

#[test]
fn forbid_overrides_permit() {
    let policies = policy_set(
        r#"
        permit(principal, action == Action::"file_read", resource) when { resource.path like "/ws/*" };
        forbid(principal, action == Action::"file_read", resource) when { resource.path like "/ws/secrets/*" };
        "#,
    );
    let entities = make_entities(&[
        ("main", json!({"path": "/ws/src/main.rs"})),
        ("key", json!({"path": "/ws/secrets/key.txt"})),
    ]);
    assert_eq!(
        respond(&policies, &entities, "file_read", "main").decision(),
        Decision::Allow
    );
    assert_eq!(
        respond(&policies, &entities, "file_read", "key").decision(),
        Decision::Deny
    );
}

#[test]
fn deterministic_over_repeated_runs() {
    let policies = policy_set(DETERMINISM_POLICIES);
    let entities = determinism_entities();

    let baseline = run_all(&policies, &entities);
    for ((action, file, expected), outcome) in REQUESTS.iter().zip(&baseline) {
        assert_eq!(outcome.0, *expected, "decision for {action} on {file}");
    }

    for run in 1..1000 {
        assert_eq!(
            run_all(&policies, &entities),
            baseline,
            "run {run} diverged from the first run"
        );
    }
}

#[test]
fn like_wildcard_crosses_slashes() {
    let policy = r#"permit(principal, action, resource) when { resource.path like "/ws/src/*" };"#;
    assert_eq!(
        decide_path(policy, "/ws/src/a/b/c.rs").decision(),
        Decision::Allow
    );

    // Not segment-aware: "/ws/src*" matches a sibling directory, "/ws/src/*" does not.
    let prefix = r#"permit(principal, action, resource) when { resource.path like "/ws/src*" };"#;
    assert_eq!(
        decide_path(prefix, "/ws/srcX/file").decision(),
        Decision::Allow
    );
    assert_eq!(
        decide_path(policy, "/ws/srcX/file").decision(),
        Decision::Deny
    );
}

#[test]
fn like_does_not_normalize() {
    let policy = r#"permit(principal, action, resource) when { resource.path like "/ws/src/*" };"#;
    // Raw string match: ".." is not resolved, so the escaping path matches.
    assert_eq!(
        decide_path(policy, "/ws/src/../../etc/passwd").decision(),
        Decision::Allow
    );
    assert_eq!(
        decide_path(policy, "/etc/passwd").decision(),
        Decision::Deny
    );
}

#[test]
fn missing_attribute_fails_closed() {
    let policies = policy_set(
        r#"permit(principal, action == Action::"file_read", resource) when { resource.path like "/ws/*" };"#,
    );
    let entities = make_entities(&[("f1", json!({}))]);
    let response = respond(&policies, &entities, "file_read", "f1");
    assert_eq!(response.decision(), Decision::Deny);
    assert!(response.diagnostics().errors().count() > 0);
}

/// Key finding: a forbid that errors is skipped, so it cannot deny. The permit then decides.
#[test]
fn erroring_forbid_is_skipped() {
    // Forbid reads an attribute the File lacks. Cedar records an error and drops the forbid.
    let policies = policy_set(
        r#"
        permit(principal, action == Action::"file_read", resource) when { resource.path like "/ws/*" };
        forbid(principal, action == Action::"file_read", resource) when { resource.classification == "secret" };
        "#,
    );
    let entities = make_entities(&[("f1", json!({"path": "/ws/secrets/key.txt"}))]);
    let response = respond(&policies, &entities, "file_read", "f1");
    assert_eq!(response.decision(), Decision::Allow);
    assert_eq!(response.diagnostics().errors().count(), 1);

    // Control: with the attribute present, the same forbid denies.
    let entities = entities_with_classification();
    let response = respond(&policies, &entities, "file_read", "f1");
    assert_eq!(response.decision(), Decision::Deny);
    assert_eq!(response.diagnostics().errors().count(), 0);

    // Same effect when the forbid reads resource.path and the permit does not read it at all.
    let policies = policy_set(
        r#"
        permit(principal, action == Action::"file_read", resource);
        forbid(principal, action == Action::"file_read", resource) when { resource.path like "/ws/secrets/*" };
        "#,
    );
    let entities = make_entities(&[("f1", json!({}))]);
    let response = respond(&policies, &entities, "file_read", "f1");
    assert_eq!(response.decision(), Decision::Allow);
    assert_eq!(response.diagnostics().errors().count(), 1);
}

fn entities_with_classification() -> Entities {
    make_entities(&[(
        "f1",
        json!({"path": "/ws/secrets/key.txt", "classification": "secret"}),
    )])
}

#[test]
fn unknown_action_denied() {
    let policies = policy_set(
        r#"permit(principal, action == Action::"file_read", resource) when { resource.path like "/ws/*" };"#,
    );
    let entities = make_entities(&[("f1", json!({"path": "/ws/src/main.rs"}))]);
    let response = respond(&policies, &entities, "teleport", "f1");
    assert_eq!(response.decision(), Decision::Deny);
    assert_eq!(response.diagnostics().reason().count(), 0);
}
