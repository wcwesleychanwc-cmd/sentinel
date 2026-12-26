//! A local plain-HTTP stub stands in for the providers, and keys live in memory. No real service,
//! key or keychain is used. All values are synthetic.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use CloudProvider::{Anthropic, Gemini, Openai};

const NOW: &str = "2026-12-24T10:00:00Z";
const KEY: &str = "SYNTHETIC-KEY-MARKER-0001";
const INTENT: &str = "SYNTHETIC-INTENT read /home/demo/ws/docs";
const ROOT: &str = "/home/demo/ws";

const PROPOSAL: &str = r#"{"name":"Synthetic","rules":[{"effect":"allow","actionKind":"file_read","resource":"/workspace/docs/**","description":null}]}"#;

#[derive(Default, Clone)]
struct Memory(Arc<Mutex<HashMap<String, String>>>, Arc<Mutex<u32>>);

impl KeyStore for Memory {
    fn get(&self, account: &str) -> Result<Option<ApiKey>, StoreError> {
        *self.1.lock().unwrap() += 1;
        let text = self.0.lock().unwrap().get(account).cloned();
        Ok(text.and_then(|text| ApiKey::new(Zeroizing::new(text))))
    }

    fn set(&self, account: &str, key: &ApiKey) -> Result<(), StoreError> {
        self.0
            .lock()
            .unwrap()
            .insert(account.to_owned(), key.expose().to_owned());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), StoreError> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

/// Reads one request: the head, then `content-length` bytes.
fn read_request(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut piece = [0; 4096];
    loop {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .filter_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(str::to_owned)
                })
                .find_map(|value| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if body.len() >= length {
                return text;
            }
        }
        match stream.read(&mut piece) {
            Ok(n) if n > 0 => bytes.extend_from_slice(&piece[..n]),
            _ => return text,
        }
    }
}

/// Answers every request with `respond` and reports each request it saw.
fn serve(respond: impl Fn(&str, &mut TcpStream) + Send + 'static) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (seen, requests) = mpsc::channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let request = read_request(&mut stream);
            let _ = seen.send(request.clone());
            respond(&request, &mut stream);
        }
    });
    (base, requests)
}

fn reply(stream: &mut TcpStream, status: u16, headers: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status} X\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// A provider that accepts the key and answers every draft with `status` and `body`.
fn provider(status: u16, body: String) -> (String, Receiver<String>) {
    serve(move |request, stream| {
        if request.starts_with("GET ") {
            reply(stream, 200, "", "{}");
        } else {
            reply(stream, status, "", &body);
        }
    })
}

/// A complete answer in each provider's shape, holding `text`.
fn complete(provider: CloudProvider, text: &str) -> Value {
    match provider {
        Anthropic => {
            json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": text}]})
        }
        Openai => json!({"status": "completed", "output": [
            {"type": "reasoning"},
            {"type": "message", "content": [{"type": "output_text", "text": text}]},
        ]}),
        Gemini => json!({"candidates": [{"finishReason": "STOP",
            "content": {"parts": [{"thought": true, "text": "hm"}, {"text": text}]}}]}),
    }
}

fn configure(
    provider: CloudProvider,
    enabled: bool,
    key: Option<&str>,
) -> ConfigureCloudModelRequest {
    ConfigureCloudModelRequest {
        provider,
        enabled,
        api_key: key.map(str::to_owned),
        model_name: None,
        consent_to_send_intent: enabled,
    }
}

fn cloud(base: &str, store: &Memory) -> CloudModels {
    let mut cloud = CloudModels::new(Box::new(store.clone()));
    cloud.stub = base.to_owned();
    cloud
}

fn enabled(provider: CloudProvider, base: &str) -> CloudModels {
    let cloud = cloud(base, &Memory::default());
    cloud
        .configure(configure(provider, true, Some(KEY)), NOW)
        .unwrap();
    cloud
}

fn propose(
    cloud: &CloudModels,
    provider: CloudProvider,
) -> Result<SecurityContract, ErrorEnvelope> {
    let req = GenerateProposedContractRequest {
        agent_id: "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A".to_owned(),
        intent: INTENT.to_owned(),
        engine: Some(ProposalSource::CloudModel),
        cloud_provider: Some(provider),
        consent_to_send_intent: None,
    };
    let mut n = 0;
    let mut ids = |prefix: &str| {
        n += 1;
        format!("{prefix}{n}")
    };
    cloud.propose(&req, ROOT, &mut ids, NOW)
}

/// The error, after checking the key is nowhere in it.
fn failure(cloud: &CloudModels, provider: CloudProvider) -> ErrorEnvelope {
    let error = propose(cloud, provider).unwrap_err();
    assert!(!format!("{error:?}").contains("SYNTHETIC"), "{error:?}");
    error
}

#[test]
fn each_provider_gets_its_own_request_and_the_path_never_leaves() {
    let cases = [
        (
            Anthropic,
            "POST /v1/messages ",
            "x-api-key: ",
            "claude-haiku-5-5",
        ),
        (
            Openai,
            "POST /v1/responses ",
            "authorization: Bearer ",
            "gpt-6-luna",
        ),
        (
            Gemini,
            "POST /v1beta/models/gemini-3.5-flash-lite:generateContent ",
            "x-goog-api-key: ",
            "",
        ),
    ];
    for (which, line, header, model) in cases {
        let (base, requests) = provider(200, complete(which, PROPOSAL).to_string());
        let cloud = enabled(which, &base);
        let check = requests.recv().unwrap();
        assert!(check.starts_with("GET /v1"), "{check}");
        let contract = propose(&cloud, which).unwrap();
        assert_eq!(contract.proposal_source, Some(ProposalSource::CloudModel));
        assert_eq!(contract.status, sentinel_types::ContractStatus::Proposed);
        assert_eq!(contract.rules[0].resource, "/home/demo/ws/docs/**");
        let request = requests.recv().unwrap();
        assert!(request.starts_with(line), "{request}");
        assert!(request.contains(&format!("{header}{KEY}")), "{request}");
        let (head, body) = request.split_once("\r\n\r\n").unwrap();
        assert!(
            !head.lines().next().unwrap().contains(KEY),
            "key in the URL"
        );
        assert!(!body.contains(KEY));
        assert!(
            body.contains("SYNTHETIC-INTENT read /workspace/docs"),
            "{body}"
        );
        assert!(!body.contains("/home/demo"), "{body}");
        let body: Value = serde_json::from_str(body).unwrap();
        match which {
            Anthropic => {
                assert!(head.contains("anthropic-version: 2023-06-01"));
                assert_eq!(body["output_config"]["format"]["type"], "json_schema");
                assert_eq!(body["model"], model);
            }
            Openai => {
                assert_eq!(body["store"], false);
                assert_eq!(body["text"]["format"]["strict"], true);
                assert_eq!(body["model"], model);
            }
            Gemini => {
                assert_eq!(
                    body["generationConfig"]["responseMimeType"],
                    "application/json"
                );
                assert!(body["generationConfig"]["responseJsonSchema"].is_object());
            }
        }
    }
}

#[test]
fn off_by_default_and_nothing_is_read_or_sent_without_consent() {
    let (base, requests) = provider(200, String::new());
    let store = Memory::default();
    let cloud = cloud(&base, &store);
    for which in PROVIDERS {
        assert_eq!(failure(&cloud, which).code, ErrorCode::ApprovalRequired);
    }
    assert_eq!(*store.1.lock().unwrap(), 0, "a key was read");
    // A key saved while off is kept, and still not used.
    let status = cloud
        .configure(configure(Openai, false, Some(KEY)), NOW)
        .unwrap();
    assert_eq!(status.state, CloudModelState::Disabled);
    assert!(status.key_configured && status.consented_at.is_none());
    assert_eq!(failure(&cloud, Openai).code, ErrorCode::ApprovalRequired);
    let mut without_consent = configure(Openai, true, Some(KEY));
    without_consent.consent_to_send_intent = false;
    let error = cloud.configure(without_consent, NOW).unwrap_err();
    assert_eq!(error.code, ErrorCode::ApprovalRequired);
    assert!(requests.try_recv().is_err(), "something was sent");
}

#[test]
fn revoked_consent_stops_use_at_once() {
    let (base, requests) = provider(200, complete(Anthropic, PROPOSAL).to_string());
    let cloud = enabled(Anthropic, &base);
    requests.recv().unwrap();
    // Even a request that is otherwise wrong revokes.
    let mut revoke = configure(Anthropic, true, None);
    revoke.consent_to_send_intent = false;
    revoke.model_name = Some("../bad".to_owned());
    cloud.configure(revoke, NOW).unwrap_err();
    assert_eq!(failure(&cloud, Anthropic).code, ErrorCode::ApprovalRequired);
    assert!(requests.try_recv().is_err());
}

#[test]
fn consent_withdrawn_during_a_request_drops_the_answer() {
    let (asked, waiting) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (base, _requests) = serve(move |request, stream| {
        if request.starts_with("POST ") {
            asked.send(()).unwrap();
            released.recv().unwrap();
        }
        reply(stream, 200, "", &complete(Openai, PROPOSAL).to_string());
    });
    let cloud = enabled(Openai, &base);
    thread::scope(|scope| {
        let draft = scope.spawn(|| failure(&cloud, Openai).code);
        waiting.recv().unwrap();
        cloud
            .configure(configure(Openai, false, None), NOW)
            .unwrap();
        release.send(()).unwrap();
        assert_eq!(draft.join().unwrap(), ErrorCode::ApprovalRequired);
    });
}

#[test]
fn a_redirect_is_not_followed() {
    let (elsewhere, followed) = provider(200, complete(Anthropic, PROPOSAL).to_string());
    let (base, _requests) = serve(move |_, stream| {
        reply(
            stream,
            307,
            &format!("location: {elsewhere}/v1/messages\r\n"),
            "",
        );
    });
    let cloud = enabled(Anthropic, &base);
    assert_eq!(failure(&cloud, Anthropic).code, ErrorCode::Internal);
    assert!(followed.try_recv().is_err(), "the key followed a redirect");
}

#[test]
fn a_refused_key_is_plain_and_the_body_is_never_shown() {
    let echo = format!(
        r#"{{"error":{{"message":"bad key {KEY}","details":[{{"reason":"API_KEY_INVALID"}}]}}}}"#
    );
    for (which, status) in [
        (Anthropic, 401),
        (Openai, 401),
        (Gemini, 400),
        (Gemini, 403),
    ] {
        let body = echo.clone();
        let (base, _requests) = serve(move |_, stream| reply(stream, status, "", &body));
        let store = Memory::default();
        let cloud = cloud(&base, &store);
        let status = cloud
            .configure(configure(which, true, Some(KEY)), NOW)
            .unwrap();
        assert_eq!(status.state, CloudModelState::Error);
        assert!(!format!("{status:?}{}", serde_json::to_string(&status).unwrap()).contains(KEY));
        let error = failure(&cloud, which);
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(error.message, "The provider refused the API key.");
    }
}

#[test]
fn refusals_cut_off_and_malformed_answers_fail() {
    let cases = [
        (
            Anthropic,
            json!({"stop_reason": "max_tokens", "content": [{"type": "text", "text": PROPOSAL}]}),
        ),
        (
            Anthropic,
            json!({"stop_reason": "refusal", "content": [{"type": "text", "text": PROPOSAL}]}),
        ),
        (
            Openai,
            json!({"status": "incomplete", "output": complete(Openai, PROPOSAL)["output"]}),
        ),
        (
            Openai,
            json!({"status": "completed", "output": [{"type": "message", "content": [
            {"type": "refusal", "refusal": "no"}, {"type": "output_text", "text": PROPOSAL}]}]}),
        ),
        (
            Gemini,
            json!({"candidates": [{"finishReason": "MAX_TOKENS", "content": {"parts": [{"text": PROPOSAL}]}}]}),
        ),
        (
            Gemini,
            json!({"promptFeedback": {"blockReason": "SAFETY"}, "candidates": complete(Gemini, PROPOSAL)["candidates"]}),
        ),
        (Gemini, json!("nonsense")),
    ];
    for (which, body) in cases {
        let (base, _requests) = provider(200, body.to_string());
        let cloud = enabled(which, &base);
        assert_eq!(failure(&cloud, which).code, ErrorCode::Internal, "{body}");
    }
}

#[test]
fn an_invalid_contract_is_refused_not_repaired() {
    for bad in [
        PROPOSAL.replace("/workspace/docs/**", "/etc/passwd"),
        PROPOSAL.replace("/workspace/docs/**", "/home/demo/ws/docs/**"),
        PROPOSAL.replace("/workspace/docs/**", "/workspace/../x"),
        r#"{"name":"x","rules":[],"status":"active"}"#.to_owned(),
    ] {
        let (base, _requests) = provider(200, complete(Anthropic, &bad).to_string());
        let cloud = enabled(Anthropic, &base);
        assert_eq!(
            failure(&cloud, Anthropic).code,
            ErrorCode::ContractInvalid,
            "{bad}"
        );
    }
}

#[test]
fn an_oversized_answer_is_refused() {
    let (base, _requests) = provider(200, "x".repeat(300 * 1024));
    let cloud = enabled(Openai, &base);
    assert_eq!(failure(&cloud, Openai).code, ErrorCode::ContractInvalid);
}

#[test]
fn a_slow_trickle_is_cut_off() {
    let (base, _requests) = serve(|request, stream| {
        if request.starts_with("GET ") {
            return reply(stream, 200, "", "{}");
        }
        let _ = write!(stream, "HTTP/1.1 200 X\r\ncontent-length: 1000\r\n\r\n");
        for _ in 0..100 {
            if stream.write_all(b" ").is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    });
    let mut cloud = cloud(&base, &Memory::default());
    cloud.draft_timeout = Duration::from_millis(600);
    cloud
        .configure(configure(Gemini, true, Some(KEY)), NOW)
        .unwrap();
    let started = Instant::now();
    assert_eq!(failure(&cloud, Gemini).code, ErrorCode::Internal);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn states_follow_the_key_and_clearing_it_turns_the_provider_off() {
    let store = Memory::default();
    // Nothing listens here.
    let cloud = cloud("http://127.0.0.1:9", &store);
    let status = cloud.configure(configure(Gemini, true, None), NOW).unwrap();
    assert_eq!(status.state, CloudModelState::KeyMissing);
    assert_eq!(failure(&cloud, Gemini).code, ErrorCode::InvalidArgument);
    let status = cloud
        .configure(configure(Gemini, true, Some(KEY)), NOW)
        .unwrap();
    assert_eq!(status.state, CloudModelState::Unreachable);
    assert_eq!(status.consented_at.as_deref(), Some(NOW));
    assert_eq!(store.0.lock().unwrap()["gemini"], KEY);
    let status = cloud.clear_key(Gemini, NOW).unwrap();
    assert_eq!(status.state, CloudModelState::Disabled);
    assert!(!status.key_configured && store.0.lock().unwrap().is_empty());
    assert_eq!(failure(&cloud, Gemini).code, ErrorCode::ApprovalRequired);
}

#[test]
fn the_real_hosts_are_fixed_and_https() {
    assert_eq!(
        PROVIDERS.map(providers::host),
        [
            "https://api.anthropic.com",
            "https://api.openai.com",
            "https://generativelanguage.googleapis.com",
        ]
    );
}

#[test]
fn bad_keys_and_model_names_are_refused_without_echo_and_keys_print_nothing() {
    let cloud = cloud("http://127.0.0.1:9", &Memory::default());
    for key in ["", "has space", "line\r\nx-evil: 1", &"k".repeat(513)] {
        let error = cloud
            .configure(configure(Openai, false, Some(key)), NOW)
            .unwrap_err();
        assert_eq!(error.message, "The API key is not valid.");
    }
    for model in ["", "a/b", "m?key=1", "a b", &"m".repeat(101)] {
        let mut request = configure(Openai, false, None);
        request.model_name = Some(model.to_owned());
        let error = cloud.configure(request, NOW).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument, "{model}");
    }
    let key = ApiKey::new(Zeroizing::new(KEY.to_owned())).unwrap();
    assert_eq!(format!("{key:?}"), "ApiKey(..)");
}
