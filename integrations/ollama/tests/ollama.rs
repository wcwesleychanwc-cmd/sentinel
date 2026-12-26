//! Public-API tests against a fake Ollama server (a one-shot `TcpListener` on 127.0.0.1:0).
//! All data is synthetic.

use std::env;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread::{self, JoinHandle};

use sentinel_contracts::{MAX_INTENT_CHARS, validate_contract};
use sentinel_ollama::{
    Dialect, SYSTEM_PROMPT, Server, disabled_status, propose, status, user_message,
};
use sentinel_types::{
    ActionKind, ContractStatus, DefaultEffect, Effect, ErrorCode, ErrorEnvelope,
    GenerateProposedContractRequest, LocalModelProvider, LocalModelState, ModelAuthority,
    PolicyRuleInput, ProposalSource, Provenance, SecurityContract, ValidateContractRequest,
};
use serde_json::{Value, json};

const ROOT: &str = "/synthetic/ws";
const AGENT: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const NOW: &str = "2026-12-20T10:00:00Z";

const VALID: &str = r#"{"name":"Read the workspace","rules":[{"effect":"allow","actionKind":"file_read","resource":"/synthetic/ws/**","description":"Read files"},{"effect":"deny","actionKind":"file_read","resource":"/synthetic/ws/.env","description":"No secrets"},{"effect":"require_approval","actionKind":"shell_exec","resource":"npm","description":"Ask first"}]}"#;

/// Serves one connection with `response` and returns the raw request it received.
fn fake(response: Vec<u8>) -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let request = read_request(&mut stream);
        let _ = stream.write_all(&response);
        request
    });
    (endpoint, handle)
}

fn read_request(stream: &mut TcpStream) -> String {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        raw.extend_from_slice(&buf[..n]);
        if let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
            let len = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if raw.len() >= end + 4 + len {
                break;
            }
        }
    }
    String::from_utf8_lossy(&raw).into_owned()
}

fn reply(status_line: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut out =
        format!("HTTP/1.1 {status_line}\r\n{headers}Connection: close\r\n\r\n").into_bytes();
    out.extend_from_slice(body);
    out
}

fn json_reply(value: Value) -> Vec<u8> {
    let body = value.to_string();
    let headers = format!(
        "Content-Type: application/json\r\nContent-Length: {}\r\n",
        body.len()
    );
    reply("200 OK", &headers, body.as_bytes())
}

/// A `/api/generate` answer whose `response` field holds `text`.
fn generated(text: &str) -> Vec<u8> {
    json_reply(json!({"model": "llama3.2", "response": text, "done": true}))
}

fn tags(names: &[&str]) -> Vec<u8> {
    let models: Vec<Value> = names.iter().map(|n| json!({"name": n})).collect();
    json_reply(json!({"models": models}))
}

fn closed_endpoint() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

fn id_source() -> impl FnMut(&str) -> String {
    let mut n = 0u64;
    move |prefix: &str| {
        n += 1;
        format!("{prefix}{n:026}")
    }
}

fn intent_request(agent_id: &str) -> GenerateProposedContractRequest {
    GenerateProposedContractRequest {
        agent_id: agent_id.to_owned(),
        intent: "read the code".to_owned(),
        engine: None,
        cloud_provider: None,
        consent_to_send_intent: None,
    }
}

/// Runs `propose` against a fake server that answers with `response`.
fn propose_against(response: Vec<u8>) -> Result<SecurityContract, ErrorEnvelope> {
    let (endpoint, _server) = fake(response);
    propose(
        &endpoint,
        "llama3.2",
        &intent_request(AGENT),
        ROOT,
        &mut id_source(),
        NOW,
    )
}

fn code_of(result: Result<SecurityContract, ErrorEnvelope>) -> ErrorCode {
    result.expect_err("expected an error").code
}

// ---- status ----

#[test]
fn status_is_ready_when_the_model_is_listed() {
    let (endpoint, server) = fake(tags(&["other:latest", "llama3.2:latest"]));
    let s = status(&endpoint, Some("llama3.2:latest"), NOW);
    assert_eq!(s.state, LocalModelState::Ready);
    assert_eq!(s.endpoint, endpoint);
    assert_eq!(s.model_name.as_deref(), Some("llama3.2:latest"));
    assert_eq!(s.last_checked_at, NOW);
    assert_eq!(s.provenance, Provenance::Real);
    assert!(
        server
            .join()
            .expect("server")
            .starts_with("GET /api/tags HTTP/1.1")
    );
}

#[test]
fn status_matches_an_untagged_name_to_latest() {
    let (endpoint, _server) = fake(tags(&["llama3.2:latest"]));
    assert_eq!(
        status(&endpoint, Some("llama3.2"), NOW).state,
        LocalModelState::Ready
    );
}

#[test]
fn status_is_ready_without_a_model_name_when_the_server_answers() {
    let (endpoint, _server) = fake(tags(&[]));
    assert_eq!(status(&endpoint, None, NOW).state, LocalModelState::Ready);
}

#[test]
fn status_is_not_installed_when_the_server_lacks_the_model() {
    let (endpoint, _server) = fake(tags(&["other:latest"]));
    assert_eq!(
        status(&endpoint, Some("llama3.2"), NOW).state,
        LocalModelState::NotInstalled
    );
}

#[test]
fn status_is_unreachable_on_a_closed_port() {
    assert_eq!(
        status(&closed_endpoint(), Some("llama3.2"), NOW).state,
        LocalModelState::Unreachable
    );
}

#[test]
fn status_is_error_on_bad_json() {
    let (endpoint, _server) = fake(json_reply(json!(["not", "an", "object"])));
    assert_eq!(status(&endpoint, None, NOW).state, LocalModelState::Error);
    let (endpoint, _server) = fake(reply("200 OK", "Content-Length: 3\r\n", b"{x}"));
    assert_eq!(status(&endpoint, None, NOW).state, LocalModelState::Error);
}

#[test]
fn status_is_error_for_a_non_loopback_endpoint_without_a_request() {
    let s = status("http://10.0.0.1:11434", None, NOW);
    assert_eq!(s.state, LocalModelState::Error);
    assert_eq!(s.endpoint, "http://10.0.0.1:11434");
}

#[test]
fn disabled_status_makes_no_request() {
    let s = disabled_status(&closed_endpoint(), Some("llama3.2"), NOW);
    assert_eq!(s.state, LocalModelState::Disabled);
    assert_eq!(s.model_name.as_deref(), Some("llama3.2"));
}

// ---- propose: valid output ----

#[test]
fn valid_output_becomes_a_local_model_proposal() {
    let (endpoint, server) = fake(generated(VALID));
    let contract = propose(
        &endpoint,
        "llama3.2",
        &intent_request(AGENT),
        ROOT,
        &mut id_source(),
        NOW,
    )
    .expect("proposal");

    assert_eq!(contract.status, ContractStatus::Proposed);
    assert_eq!(contract.default_effect, DefaultEffect::Deny);
    assert_eq!(contract.proposal_source, Some(ProposalSource::LocalModel));
    assert_eq!(contract.provenance, Provenance::Real);
    assert_eq!(contract.agent_id, AGENT);
    assert_eq!(contract.name, "Read the workspace");
    assert_eq!(contract.intent, None);
    assert_eq!(contract.approved_at, None);
    assert_eq!(contract.created_at, NOW);
    assert_eq!(contract.updated_at, NOW);

    assert!(contract.id.starts_with("ctr_"));
    assert_eq!(contract.rules.len(), 3);
    for rule in &contract.rules {
        assert!(rule.id.starts_with("rul_"));
        assert_eq!(rule.contract_id, contract.id);
        assert!(rule.enabled);
    }
    assert_eq!(contract.rules[0].effect, Effect::Allow);
    assert_eq!(contract.rules[0].action_kind, ActionKind::FileRead);

    let check = ValidateContractRequest {
        agent_id: contract.agent_id.clone(),
        name: contract.name.clone(),
        rules: contract
            .rules
            .iter()
            .map(|r| PolicyRuleInput {
                effect: r.effect,
                action_kind: r.action_kind,
                resource: r.resource.clone(),
                description: r.description.clone(),
                enabled: r.enabled,
            })
            .collect(),
    };
    assert!(validate_contract(&check).valid);

    let request = server.join().expect("server");
    assert!(request.starts_with("POST /api/generate HTTP/1.1"));
}

#[test]
fn chunked_response_is_parsed() {
    let envelope = json!({"model": "llama3.2", "response": VALID, "done": true}).to_string();
    let (a, b) = envelope.split_at(envelope.len() / 2);
    let wire = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
        a.len(),
        b.len()
    );
    assert_eq!(
        propose_against(wire.into_bytes())
            .expect("proposal")
            .rules
            .len(),
        3
    );
}

#[test]
fn request_body_holds_only_the_intent_and_the_workspace_root() {
    let (endpoint, server) = fake(generated(VALID));
    propose(
        &endpoint,
        "llama3.2",
        &intent_request(AGENT),
        ROOT,
        &mut id_source(),
        NOW,
    )
    .expect("proposal");
    let request = server.join().expect("server");

    let (_, body) = request.split_once("\r\n\r\n").expect("request split");
    let body: Value = serde_json::from_str(body).expect("json body");
    let mut keys: Vec<&str> = body
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["format", "model", "prompt", "stream", "system"]);
    assert_eq!(body["stream"], json!(false));
    assert_eq!(body["format"], json!("json"));
    assert_eq!(body["model"], json!("llama3.2"));
    assert_eq!(
        body["prompt"],
        json!("Workspace root: /synthetic/ws\nIntent: read the code")
    );
    assert!(!body["system"].as_str().expect("system").is_empty());
    if let Some(home) = env::var("HOME").ok().filter(|h| h.len() > 1) {
        assert!(!request.contains(&home), "request leaked HOME");
    }
}

// ---- propose: rejected output ----

#[test]
fn output_that_breaks_the_schema_or_validation_is_contract_invalid() {
    let rule = |effect: &str, kind: &str, resource: &str| {
        format!(
            r#"{{"effect":"{effect}","actionKind":"{kind}","resource":"{resource}","description":"d"}}"#
        )
    };
    let wrap = |rules: &str| format!(r#"{{"name":"x","rules":[{rules}]}}"#);
    let many = vec![rule("allow", "file_read", "/synthetic/ws/**"); 51].join(",");
    let cases: Vec<(&str, String)> = vec![
        (
            "extra top-level field",
            r#"{"name":"x","rules":[],"status":"active"}"#.to_owned(),
        ),
        (
            "model sets defaultEffect",
            r#"{"name":"x","rules":[],"defaultEffect":"allow"}"#.to_owned(),
        ),
        (
            "model sets proposalSource",
            r#"{"name":"x","rules":[],"proposalSource":"template"}"#.to_owned(),
        ),
        (
            "extra rule field",
            wrap(
                r#"{"effect":"allow","actionKind":"file_read","resource":"/synthetic/ws/**","enabled":false}"#,
            ),
        ),
        (
            "unknown effect",
            wrap(&rule("maybe", "file_read", "/synthetic/ws/**")),
        ),
        (
            "unknown actionKind",
            wrap(&rule("allow", "network", "docs.rs:443")),
        ),
        (
            "relative resource",
            wrap(&rule("allow", "file_read", "src/**")),
        ),
        ("empty name", r#"{"name":"  ","rules":[]}"#.to_owned()),
        (
            "name over 120 characters",
            format!(r#"{{"name":"{}","rules":[]}}"#, "n".repeat(121)),
        ),
        (
            "description over 200 characters",
            wrap(&format!(
                r#"{{"effect":"allow","actionKind":"file_read","resource":"/synthetic/ws/**","description":"{}"}}"#,
                "d".repeat(201)
            )),
        ),
        ("51 rules", wrap(&many)),
        ("not JSON", "here is your contract".to_owned()),
    ];
    for (label, text) in cases {
        assert_eq!(
            code_of(propose_against(generated(&text))),
            ErrorCode::ContractInvalid,
            "{label}"
        );
    }
}

#[test]
fn oversized_body_is_rejected() {
    let body = "a".repeat(256 * 1024 + 1);
    let wire = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    assert_eq!(
        code_of(propose_against(wire.into_bytes())),
        ErrorCode::ContractInvalid
    );
}

#[test]
fn error_messages_never_echo_model_output() {
    const MARKER: &str = "PLANTED_MARKER_9F3A";
    let outputs = [
        format!(r#"{{"name":"x","rules":[],"status":"{MARKER}"}}"#),
        format!(
            r#"{{"name":"x","rules":[{{"effect":"{MARKER}","actionKind":"file_read","resource":"/synthetic/ws/**"}}]}}"#
        ),
        format!(
            r#"{{"name":"x","rules":[{{"effect":"allow","actionKind":"file_read","resource":"{MARKER}"}}]}}"#
        ),
        format!(r#"{{"name":"x\u0007{MARKER}","rules":[]}}"#),
    ];
    for text in outputs {
        let err = propose_against(generated(&text)).expect_err("rejected");
        assert!(!format!("{err:?}").contains(MARKER));
        assert!(!serde_json::to_string(&err).expect("json").contains(MARKER));
    }
}

#[test]
fn bad_agent_id_is_an_invalid_argument() {
    let (endpoint, _server) = fake(generated(VALID));
    let result = propose(
        &endpoint,
        "llama3.2",
        &intent_request("agt_bad"),
        ROOT,
        &mut id_source(),
        NOW,
    );
    assert_eq!(code_of(result), ErrorCode::InvalidArgument);
}

#[test]
fn bad_workspace_root_is_an_invalid_argument_before_any_request() {
    // The closed port would give local_model_unavailable, so this also proves the root is checked first.
    for root in ["/", "", "/synthetic/ws/**"] {
        let result = propose(
            &closed_endpoint(),
            "llama3.2",
            &intent_request(AGENT),
            root,
            &mut id_source(),
            NOW,
        );
        assert_eq!(code_of(result), ErrorCode::InvalidArgument, "{root:?}");
    }
}

// ---- propose: transport ----

#[test]
fn unreachable_model_is_local_model_unavailable() {
    let result = propose(
        &closed_endpoint(),
        "llama3.2",
        &intent_request(AGENT),
        ROOT,
        &mut id_source(),
        NOW,
    );
    assert_eq!(code_of(result), ErrorCode::LocalModelUnavailable);
}

#[test]
fn model_not_pulled_is_local_model_unavailable() {
    // Ollama answers 404 when the model is not pulled.
    let not_pulled = reply(
        "404 Not Found",
        "Content-Type: application/json\r\nContent-Length: 27\r\n",
        br#"{"error":"model not found"}"#,
    );
    assert_eq!(
        code_of(propose_against(not_pulled)),
        ErrorCode::LocalModelUnavailable
    );
}

#[test]
fn non_loopback_endpoints_are_invalid_arguments_without_a_request() {
    for endpoint in [
        "http://10.0.0.1:11434",
        "https://127.0.0.1",
        "http://example.com",
    ] {
        let result = propose(
            endpoint,
            "llama3.2",
            &intent_request(AGENT),
            ROOT,
            &mut id_source(),
            NOW,
        );
        assert_eq!(code_of(result), ErrorCode::InvalidArgument, "{endpoint}");
    }
}

// ---- parse_proposal: containment and direct parsing ----

/// Parses model text directly, with no server.
fn parse(text: &str) -> Result<SecurityContract, ErrorEnvelope> {
    sentinel_ollama::parse_proposal(text, &intent_request(AGENT), ROOT, &mut id_source(), NOW)
}

/// A one-rule proposal with the given effect, kind and resource.
fn one_rule(effect: &str, kind: &str, resource: &str) -> String {
    format!(
        r#"{{"name":"x","rules":[{{"effect":"{effect}","actionKind":"{kind}","resource":"{resource}"}}]}}"#
    )
}

#[test]
fn file_rules_outside_the_workspace_root_are_rejected() {
    let outside = [
        ("allow", "file_read", "/etc/**"),
        ("allow", "file_write", "/etc/hosts"),
        ("allow", "file_delete", "/Users/someone/.ssh/**"),
        ("allow", "file_read", "/synthetic/ws/../x"),
        ("allow", "file_read", "/synthetic/ws/../x/**"),
        ("allow", "file_read", "/synthetic/wsx/**"),
        ("allow", "file_read", "/synthetic/ws-other/**"),
        ("deny", "file_read", "/etc/**"),
    ];
    for (effect, kind, resource) in outside {
        let err = parse(&one_rule(effect, kind, resource)).expect_err(resource);
        assert_eq!(err.code, ErrorCode::ContractInvalid, "{resource}");
        let details = err.details.expect("paths");
        assert_eq!(
            details["errors"][0]["path"],
            json!("rules[0].resource"),
            "{resource}"
        );
    }
}

#[test]
fn file_rules_inside_the_workspace_root_are_accepted() {
    for resource in [
        "/synthetic/ws",
        "/synthetic/ws/**",
        "/synthetic/ws/src/**",
        "/synthetic/ws/.env",
    ] {
        let effect = if resource.ends_with(".env") {
            "deny"
        } else {
            "allow"
        };
        let contract = parse(&one_rule(effect, "file_read", resource))
            .unwrap_or_else(|e| panic!("{resource}: {e:?}"));
        assert_eq!(contract.rules[0].resource, resource);
    }
}

#[test]
fn network_shell_and_mcp_rules_are_not_containment_checked() {
    let text = r#"{"name":"x","rules":[
        {"effect":"allow","actionKind":"network_connect","resource":"docs.rs:443"},
        {"effect":"require_approval","actionKind":"shell_exec","resource":"npm"},
        {"effect":"allow","actionKind":"mcp_call","resource":"files/read"},
        {"effect":"deny","actionKind":"secret_access","resource":"API_TOKEN"}
    ]}"#;
    assert_eq!(parse(text).expect("proposal").rules.len(), 4);
}

#[test]
fn oversized_intent_is_invalid_argument_before_any_request() {
    let mut req = intent_request(AGENT);
    req.intent = "i".repeat(MAX_INTENT_CHARS + 1);
    let result = propose(
        &closed_endpoint(),
        "llama3.2",
        &req,
        ROOT,
        &mut id_source(),
        NOW,
    );
    assert_eq!(code_of(result), ErrorCode::InvalidArgument);

    // At the limit the request goes ahead, so the closed port is what fails.
    req.intent = "i".repeat(MAX_INTENT_CHARS);
    let result = propose(
        &closed_endpoint(),
        "llama3.2",
        &req,
        ROOT,
        &mut id_source(),
        NOW,
    );
    assert_eq!(code_of(result), ErrorCode::LocalModelUnavailable);
}

#[test]
fn system_prompt_and_user_message_are_public_and_match_the_request() {
    assert!(SYSTEM_PROMPT.contains("JSON"));
    // Without this, "don't use the internet" drafts a deny rule for `*`, which fails validation.
    assert!(SYSTEM_PROMPT.contains("write no rule for it"));
    assert_eq!(
        user_message(ROOT, "read the code"),
        "Workspace root: /synthetic/ws\nIntent: read the code"
    );
}

// ---- OpenAI-compatible dialect (LM Studio) ----

const LM_MODEL: &str = "meta-llama-3.1-8b-instruct";

fn openai(endpoint: &str) -> Server {
    Server::new(Dialect::OpenAiCompatible, endpoint)
}

/// A `GET /v1/models` answer listing `ids`.
fn models(ids: &[&str]) -> Vec<u8> {
    let data: Vec<Value> = ids
        .iter()
        .map(|id| json!({"id": id, "object": "model"}))
        .collect();
    json_reply(json!({"object": "list", "data": data}))
}

/// A `POST /v1/chat/completions` answer whose `choices[0].message.content` is `content`.
fn chat_reply(content: Value) -> Vec<u8> {
    json_reply(json!({
        "id": "chatcmpl-synthetic",
        "object": "chat.completion",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
    }))
}

/// Runs an OpenAI-compatible proposal against a fake server. Returns the result and the raw request.
fn openai_propose(response: Vec<u8>) -> (Result<SecurityContract, ErrorEnvelope>, String) {
    let (endpoint, server) = fake(response);
    let result = openai(&endpoint).propose(
        LM_MODEL,
        &intent_request(AGENT),
        ROOT,
        &mut id_source(),
        NOW,
    );
    (result, server.join().expect("server"))
}

fn openai_body(request: &str) -> Value {
    let (_, body) = request.split_once("\r\n\r\n").expect("request split");
    serde_json::from_str(body).expect("json body")
}

#[test]
fn openai_status_is_ready_when_the_model_is_listed() {
    let (endpoint, server) = fake(models(&[LM_MODEL, "other-model"]));
    let s = openai(&endpoint).status(Some(LM_MODEL), NOW);
    assert_eq!(s.state, LocalModelState::Ready);
    assert_eq!(s.provider, LocalModelProvider::OpenAiCompatible);
    assert_eq!(s.endpoint, endpoint);
    assert_eq!(s.authority, ModelAuthority::Advisory);
    assert_eq!(s.provenance, Provenance::Real);
    assert!(
        server
            .join()
            .expect("server")
            .starts_with("GET /v1/models HTTP/1.1")
    );
}

#[test]
fn openai_status_is_not_installed_when_the_model_is_missing() {
    let (endpoint, _server) = fake(models(&["other-model"]));
    assert_eq!(
        openai(&endpoint).status(Some(LM_MODEL), NOW).state,
        LocalModelState::NotInstalled
    );

    // OpenAI-compatible ids are matched exactly. There is no `:latest` rule.
    let (endpoint, _server) = fake(models(&[&format!("{LM_MODEL}:latest")]));
    assert_eq!(
        openai(&endpoint).status(Some(LM_MODEL), NOW).state,
        LocalModelState::NotInstalled
    );
}

#[test]
fn openai_status_is_unreachable_or_error_on_bad_json() {
    assert_eq!(
        openai(&closed_endpoint()).status(Some(LM_MODEL), NOW).state,
        LocalModelState::Unreachable
    );
    let (endpoint, _server) = fake(json_reply(json!({"unexpected": true})));
    assert_eq!(
        openai(&endpoint).status(Some(LM_MODEL), NOW).state,
        LocalModelState::Error
    );
}

#[test]
fn openai_valid_output_becomes_a_local_model_proposal_that_passes_validation() {
    let (result, _request) = openai_propose(chat_reply(json!(VALID)));
    let contract = result.expect("proposal");
    assert_eq!(contract.proposal_source, Some(ProposalSource::LocalModel));
    assert_eq!(contract.status, ContractStatus::Proposed);
    assert_eq!(contract.default_effect, DefaultEffect::Deny);
    assert_eq!(contract.rules.len(), 3);
    let check = ValidateContractRequest {
        agent_id: contract.agent_id.clone(),
        name: contract.name.clone(),
        rules: contract
            .rules
            .iter()
            .map(|r| PolicyRuleInput {
                effect: r.effect,
                action_kind: r.action_kind,
                resource: r.resource.clone(),
                description: r.description.clone(),
                enabled: r.enabled,
            })
            .collect(),
    };
    assert!(validate_contract(&check).valid);
}

#[test]
fn openai_request_has_messages_json_schema_and_zero_temperature() {
    let (_result, request) = openai_propose(chat_reply(json!(VALID)));
    assert!(request.starts_with("POST /v1/chat/completions HTTP/1.1"));
    let body = openai_body(&request);

    let mut keys: Vec<&str> = body
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "messages",
            "model",
            "response_format",
            "stream",
            "temperature"
        ]
    );
    assert_eq!(body["model"], json!(LM_MODEL));
    assert_eq!(body["temperature"], json!(0));
    assert_eq!(body["stream"], json!(false));

    let messages = body["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"], json!("system"));
    assert_eq!(messages[0]["content"], json!(SYSTEM_PROMPT));
    assert_eq!(messages[1]["role"], json!("user"));
    assert_eq!(
        messages[1]["content"],
        json!(user_message(ROOT, "read the code"))
    );
    assert!(
        messages[1]["content"]
            .as_str()
            .expect("content")
            .contains("read the code")
    );

    assert_eq!(body["response_format"]["type"], json!("json_schema"));
    assert_eq!(
        body["response_format"]["json_schema"]["name"],
        json!("contract_proposal")
    );
    let effects = &body["response_format"]["json_schema"]["schema"]["properties"]["rules"]["items"]
        ["properties"]["effect"]["enum"];
    assert_eq!(effects, &json!(["allow", "deny", "require_approval"]));
}

#[test]
fn openai_leading_think_block_is_stripped_before_parsing() {
    let text = format!("<think>\nread the request, deny env files\n</think>\n\n{VALID}");
    let (result, _request) = openai_propose(chat_reply(json!(text)));
    assert_eq!(result.expect("proposal").rules.len(), 3);

    // Only a leading block is removed. An unclosed block is not guessed at.
    let (result, _request) =
        openai_propose(chat_reply(json!(format!("<think>never closed {VALID}"))));
    assert_eq!(code_of(result), ErrorCode::ContractInvalid);
}

#[test]
fn openai_missing_fields_are_local_model_unavailable() {
    let no_choices = json_reply(json!({"id": "x", "object": "chat.completion"}));
    assert_eq!(
        code_of(openai_propose(no_choices).0),
        ErrorCode::LocalModelUnavailable
    );

    let empty_choices = json_reply(json!({"choices": []}));
    assert_eq!(
        code_of(openai_propose(empty_choices).0),
        ErrorCode::LocalModelUnavailable
    );

    let null_content = chat_reply(Value::Null);
    assert_eq!(
        code_of(openai_propose(null_content).0),
        ErrorCode::LocalModelUnavailable
    );

    let not_found = reply(
        "404 Not Found",
        "Content-Type: application/json\r\nContent-Length: 27\r\n",
        br#"{"error":"model not found"}"#,
    );
    assert_eq!(
        code_of(openai_propose(not_found).0),
        ErrorCode::LocalModelUnavailable
    );
}

#[test]
fn openai_non_json_content_is_contract_invalid_and_never_echoed() {
    const MARKER: &str = "PLANTED_MARKER_LMSTUDIO_7C2D";
    let (result, _request) = openai_propose(chat_reply(json!(format!("Sure! {MARKER}"))));
    let err = result.expect_err("rejected");
    assert_eq!(err.code, ErrorCode::ContractInvalid);
    assert!(!format!("{err:?}").contains(MARKER));
    assert!(!serde_json::to_string(&err).expect("json").contains(MARKER));
}

#[test]
fn openai_refuses_non_loopback_endpoints() {
    for endpoint in [
        "http://10.0.0.1:1234",
        "https://127.0.0.1:1234",
        "http://example.com:1234",
    ] {
        let result = openai(endpoint).propose(
            LM_MODEL,
            &intent_request(AGENT),
            ROOT,
            &mut id_source(),
            NOW,
        );
        assert_eq!(code_of(result), ErrorCode::InvalidArgument, "{endpoint}");
        assert_eq!(
            openai(endpoint).status(Some(LM_MODEL), NOW).state,
            LocalModelState::Error,
            "{endpoint}"
        );
    }
}

#[test]
fn openai_unreachable_server_is_local_model_unavailable() {
    let result = openai(&closed_endpoint()).propose(
        LM_MODEL,
        &intent_request(AGENT),
        ROOT,
        &mut id_source(),
        NOW,
    );
    assert_eq!(code_of(result), ErrorCode::LocalModelUnavailable);
}

#[test]
fn server_read_timeout_is_configurable() {
    // A server that accepts and then stays silent. The short timeout must end the call.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let endpoint = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("addr").port()
    );
    let silent = thread::spawn(move || {
        let (_stream, _) = listener.accept().expect("accept");
        thread::sleep(std::time::Duration::from_secs(2));
    });
    let mut server = openai(&endpoint);
    server.read_timeout = std::time::Duration::from_millis(200);
    let result = server.propose(
        LM_MODEL,
        &intent_request(AGENT),
        ROOT,
        &mut id_source(),
        NOW,
    );
    assert_eq!(code_of(result), ErrorCode::LocalModelUnavailable);
    silent.join().expect("silent server");
}
