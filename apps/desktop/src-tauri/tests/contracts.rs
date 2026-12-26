//! Proposals, diff, contract creation and the local model, judged over the real hook socket. Synthetic data only.
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use common::*;
use sentinel_cloud_models::{ApiKey, KeyStore, StoreError};
use sentinel_desktop::{AppState, AuditStore, start_hook_server};
use sentinel_ipc::HookResponse;
use sentinel_types::{
    ActionKind, ContractStatus, Effect, ErrorCode, EventCategory, LocalModelState, ProposalSource,
    Provenance, SecurityContract, SecurityEvent,
};
use serde_json::{Value, json};

const AGENT: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";

fn ask(socket: &Path, req: &sentinel_ipc::HookRequest) -> HookResponse {
    let mut stream = UnixStream::connect(socket).unwrap();
    let mut line = serde_json::to_string(req).unwrap();
    line.push('\n');
    stream.write_all(line.as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    serde_json::from_str(&reply).unwrap()
}

struct Rig {
    hook: sentinel_desktop::Hook,
    state: Arc<AppState>,
    token: String,
    audit: Arc<AuditStore>,
    scratch: Scratch,
}

/// The loaded contract allows `ls` and gates `git`, for a well-formed agent id.
fn rig() -> Rig {
    let scratch = Scratch::new();
    let mut contract = scratch.contract_json();
    contract["agentId"] = json!(AGENT);
    let file = scratch.0.join("contract.json");
    std::fs::write(&file, contract.to_string()).unwrap();
    let audit = Arc::new(AuditStore::open(&scratch.0.join("data")).unwrap());
    let hook = start_hook_server(
        &file,
        &scratch.workspace(),
        &scratch.0,
        30,
        Arc::clone(&audit),
    )
    .unwrap();
    let token = std::fs::read_to_string(&hook.token_file).unwrap();
    let state =
        Arc::new(AppState::new(Some(hook.authorizer.clone())).with_audit(Arc::clone(&audit)));
    Rig {
        hook,
        state,
        token,
        audit,
        scratch,
    }
}

impl Rig {
    fn request(&self, resource: &str) -> sentinel_ipc::HookRequest {
        let mut r = hook_request(&self.scratch.workspace(), resource);
        r.session_token = self.token.clone();
        r
    }
    fn run(&self, resource: &str) -> HookResponse {
        ask(&self.hook.socket, &self.request(resource))
    }
    fn write(&self, relative: &str) -> HookResponse {
        let path = self.scratch.workspace().join(relative);
        let mut r = self.request(path.to_str().unwrap());
        r.tool_name = "Write".to_owned();
        r.action_kind = ActionKind::FileWrite;
        ask(&self.hook.socket, &r)
    }
    fn root(&self) -> String {
        self.scratch.workspace().to_str().unwrap().to_owned()
    }
    fn contracts(&self) -> Vec<SecurityContract> {
        self.state.list_contracts(json!({})).unwrap()
    }
    fn propose(&self, extra: Value) -> Result<SecurityContract, sentinel_types::ErrorEnvelope> {
        let mut req = json!({ "agentId": AGENT, "intent": "run the tests" });
        for (k, v) in extra.as_object().unwrap() {
            req[k] = v.clone();
        }
        self.state.generate_proposed_contract(req)
    }
    fn events(&self, category: EventCategory) -> Vec<SecurityEvent> {
        self.state
            .get_audit_history(json!({ "limit": 200 }))
            .unwrap()
            .items
            .into_iter()
            .filter(|e| e.category == category)
            .collect()
    }
}

/// A `create_contract` request with `(effect, actionKind, resource)` rules.
fn create(rules: &[(&str, &str, &str)]) -> Value {
    let rules: Vec<Value> = rules
        .iter()
        .map(|(effect, kind, resource)| {
            json!({ "effect": effect, "actionKind": kind, "resource": resource, "enabled": true })
        })
        .collect();
    json!({ "agentId": AGENT, "name": "synthetic next", "rules": rules, "userConfirmed": true })
}

/// The create request a UI builds from a proposal.
fn accept(p: &SecurityContract) -> Value {
    let rules: Vec<Value> = p
        .rules
        .iter()
        .map(|r| {
            json!({ "effect": r.effect, "actionKind": r.action_kind, "resource": r.resource,
                    "enabled": r.enabled })
        })
        .collect();
    json!({ "agentId": p.agent_id, "name": p.name, "rules": rules, "userConfirmed": true })
}

#[test]
fn propose_diff_create_and_the_next_request_is_judged_by_the_new_contract() {
    let r = rig();
    assert_eq!(r.run("cargo test").effect, Effect::Deny);
    assert_eq!(r.run("ls").effect, Effect::Allow);

    let agents = r.state.list_agents().unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].id, AGENT);
    assert_eq!(agents[0].provenance, Provenance::Simulated);

    let proposal = r.propose(json!({ "engine": "template" })).unwrap();
    assert_eq!(proposal.status, ContractStatus::Proposed);
    assert_eq!(proposal.proposal_source, Some(ProposalSource::Template));
    assert!(
        proposal
            .rules
            .iter()
            .any(|x| x.resource == format!("{}/**", r.root()))
    );
    // A proposal changes nothing.
    assert_eq!(r.run("cargo test").effect, Effect::Deny);
    assert_eq!(r.contracts().len(), 1);

    let graph = r
        .state
        .calculate_permission_diff(
            json!({ "baseContractId": "ctr_1", "targetContractId": proposal.id }),
        )
        .unwrap();
    assert!(graph.edges.iter().any(|e| e.to == "resource:cargo"));
    assert!(graph.edges.iter().any(|e| e.to == "resource:ls"));

    let created = r.state.create_contract(accept(&proposal)).unwrap();
    assert_eq!(created.status, ContractStatus::Active);
    assert_eq!(created.provenance, Provenance::Simulated);
    assert_ne!(created.id, proposal.id);
    assert!(created.approved_at.is_some());
    assert!(created.rules.iter().all(|x| x.contract_id == created.id));

    assert_eq!(r.run("cargo test").effect, Effect::Allow);
    assert_eq!(
        r.run("ls").effect,
        Effect::Deny,
        "only the old contract allowed it"
    );

    let session = r.hook.authorizer.session().unwrap();
    assert_eq!(session.contract_id, created.id);
    assert_eq!(
        r.events(EventCategory::Decision)[0].session_id.as_deref(),
        Some(session.id.as_str())
    );

    let listed = r.contracts();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0], created);
    assert_eq!(listed[1].id, "ctr_1");
    assert_eq!(listed[1].status, ContractStatus::Superseded);
    let by_status = r
        .state
        .list_contracts(json!({ "status": "superseded" }))
        .unwrap();
    assert_eq!(by_status.len(), 1);
    // The superseded one is still diffable, and cannot be revoked.
    r.state
        .calculate_permission_diff(
            json!({ "baseContractId": "ctr_1", "targetContractId": created.id }),
        )
        .unwrap();
    assert_eq!(
        code(r.state.revoke_permissions(json!({ "contractId": "ctr_1" }))),
        ErrorCode::Conflict
    );
    assert_eq!(r.run("cargo test").effect, Effect::Allow);

    let contract_event = &r.events(EventCategory::Contract)[0];
    assert_eq!(
        Value::Object(contract_event.details.clone().unwrap()),
        json!({ "contractId": created.id, "status": "active", "supersededContractId": "ctr_1" })
    );
    let session_event = &r.events(EventCategory::Session)[0];
    assert_eq!(
        Value::Object(session_event.details.clone().unwrap()),
        json!({ "sessionId": session.id, "contractId": created.id, "state": "active" })
    );
}

#[test]
fn a_refused_create_changes_nothing() {
    let r = rig();
    let before = (r.contracts(), r.hook.authorizer.session().unwrap());
    let ok = create(&[("allow", "shell_exec", "cargo")]);
    let with = |key: &str, value: Value| {
        let mut v = ok.clone();
        v[key] = value;
        v
    };
    for (req, want) in [
        (
            with("userConfirmed", json!(false)),
            ErrorCode::ApprovalRequired,
        ),
        (
            create(&[("allow", "shell_exec", "rm -rf")]),
            ErrorCode::ContractInvalid,
        ),
        (
            with("agentId", json!("agt_01J9Z3K8V0XQ7T5R2M4N6P8S0B")),
            ErrorCode::NotFound,
        ),
        (with("status", json!("active")), ErrorCode::InvalidArgument),
    ] {
        assert_eq!(code(r.state.create_contract(req)), want);
    }
    assert_eq!(
        (r.contracts(), r.hook.authorizer.session().unwrap()),
        before
    );
    assert!(r.events(EventCategory::Contract).is_empty());
    assert_eq!(r.run("cargo test").effect, Effect::Deny);
    assert_eq!(r.run("ls").effect, Effect::Allow);

    let invalid = r
        .state
        .create_contract(create(&[("allow", "shell_exec", "rm -rf")]))
        .unwrap_err();
    assert_eq!(
        invalid.details.unwrap()["errors"][0]["path"],
        "rules[0].resource"
    );
    let check = r
        .state
        .validate_contract(json!({ "agentId": AGENT, "name": "", "rules": [] }))
        .unwrap();
    assert!(!check.valid);
    assert_eq!(
        code(r.propose(json!({ "agentId": "agt_nope" }))),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            r.state
                .calculate_permission_diff(json!({ "targetContractId": "ctr_nope" }))
        ),
        ErrorCode::NotFound
    );
}

#[test]
fn if_the_audit_log_fails_nothing_is_created_and_the_old_contract_still_decides() {
    let r = rig();
    let before = (r.contracts(), r.hook.authorizer.session().unwrap());
    r.audit.close_for_test();
    let out = r
        .state
        .create_contract(create(&[("allow", "shell_exec", "cargo")]));
    assert_eq!(code(out), ErrorCode::Internal);
    assert_eq!(
        (r.contracts(), r.hook.authorizer.session().unwrap()),
        before
    );
    // Every allow is now refused for the missing log, which shows the contract still allows `ls` only.
    assert_eq!(r.run("ls").reason, "audit log unavailable");
    assert_eq!(r.run("cargo test").reason, "No rule allows this action.");
}

#[test]
fn a_waiting_approval_is_denied_by_a_create_and_cannot_be_approved_afterwards() {
    let r = rig();
    let (socket, gated) = (r.hook.socket.clone(), r.request("git status"));
    let waiter = std::thread::spawn(move || ask(&socket, &gated));
    let approval = wait_pending(&r.state);
    let t = Instant::now();
    // Even a contract that allows the same program does not carry the old request over.
    r.state
        .create_contract(create(&[("allow", "shell_exec", "git")]))
        .unwrap();
    let late = r
        .state
        .resolve_approval(json!({ "approvalId": approval.id, "resolution": "approve" }));
    assert_eq!(code(late), ErrorCode::ApprovalExpired);
    let answer = waiter.join().unwrap();
    assert!(t.elapsed() < Duration::from_secs(10), "window is 30 s");
    assert_eq!(
        (answer.effect, answer.reason.as_str()),
        (Effect::Deny, "The contract was replaced.")
    );
    let pending = r
        .state
        .list_approvals(json!({ "status": "pending" }))
        .unwrap();
    assert!(pending.is_empty());
    assert_eq!(r.run("git status").effect, Effect::Allow);
}

#[test]
fn create_works_after_a_whole_revoke_and_the_revoked_contract_stays_revoked() {
    let r = rig();
    r.state
        .revoke_permissions(json!({ "contractId": "ctr_1" }))
        .unwrap();
    assert_eq!(r.run("ls").effect, Effect::Deny);
    let created = r
        .state
        .create_contract(create(&[("allow", "shell_exec", "cargo")]))
        .unwrap();
    assert_eq!(r.run("cargo test").effect, Effect::Allow);
    assert_eq!(r.run("ls").effect, Effect::Deny);
    let listed = r.contracts();
    assert_eq!(listed[0].id, created.id);
    assert_eq!(listed[1].status, ContractStatus::Revoked);
    // And the new contract can be revoked.
    r.state
        .revoke_permissions(json!({ "contractId": created.id }))
        .unwrap();
    assert_eq!(r.run("cargo test").effect, Effect::Deny);
    assert_eq!(r.contracts().len(), 2);
}

#[test]
fn agent_settings_stay_protected_under_a_created_contract() {
    let r = rig();
    let everything = format!("{}/**", r.root());
    r.state
        .create_contract(create(&[("allow", "file_write", &everything)]))
        .unwrap();
    assert_eq!(r.write("src.rs").effect, Effect::Allow);
    for path in [".claude/settings.json", ".claude/settings.local.json"] {
        let answer = r.write(path);
        assert_eq!(
            (answer.effect, answer.reason.as_str()),
            (Effect::Deny, "Agent settings are protected."),
            "{path}"
        );
    }
}

/// A looping OpenAI-compatible server: `/v1/models` lists one model and the chat answers `content`.
/// With `gate`, a chat request is answered only once the gate is released.
fn fake_model(content: String, gate: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let request = loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw).into_owned();
                let complete = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0);
                    body.len() >= len
                });
                if n == 0 || complete {
                    break text;
                }
            };
            let body = if request.starts_with("GET /v1/models") {
                json!({ "data": [{ "id": "text-embed-x" }, { "id": "synthetic-model" }] })
            } else {
                assert!(request.contains("\"synthetic-model\""), "{request}");
                if let Some((entered, release)) = &gate {
                    entered.send(()).unwrap();
                    release.recv().unwrap();
                }
                json!({ "choices": [{ "message": { "content": content } }] })
            }
            .to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    endpoint
}

fn model_reply(root: &str) -> String {
    json!({ "name": "Model proposal", "rules": [
        { "effect": "allow", "actionKind": "file_read", "resource": format!("{root}/**") }
    ] })
    .to_string()
}

#[test]
fn local_model_is_used_when_ready_and_an_explicit_engine_never_falls_back() {
    let r = rig();
    // Disabled by default.
    let status = r.state.get_local_model_status().unwrap();
    assert_eq!(status.state, LocalModelState::Disabled);
    assert_eq!(status.endpoint, "http://127.0.0.1:1234");
    assert_eq!(
        code(r.propose(json!({ "engine": "local_model" }))),
        ErrorCode::LocalModelUnavailable
    );
    assert_eq!(
        r.propose(json!({})).unwrap().proposal_source,
        Some(ProposalSource::Template)
    );

    // Not loopback: refused, and nothing changes.
    let bad = r
        .state
        .configure_local_model(json!({ "enabled": true, "endpoint": "http://example.com:1234" }));
    assert_eq!(code(bad), ErrorCode::InvalidArgument);
    assert_eq!(
        r.state.get_local_model_status().unwrap().state,
        LocalModelState::Disabled
    );

    let endpoint = fake_model(model_reply(&r.root()), None);
    let status = r
        .state
        .configure_local_model(json!({ "enabled": true, "endpoint": endpoint }))
        .unwrap();
    assert_eq!(status.state, LocalModelState::Ready);
    for extra in [json!({}), json!({ "engine": "local_model" })] {
        let p = r.propose(extra).unwrap();
        assert_eq!(p.proposal_source, Some(ProposalSource::LocalModel));
        assert_eq!(p.status, ContractStatus::Proposed);
    }

    // Bad output is an error, not a fallback.
    r.state
        .configure_local_model(
            json!({ "enabled": true, "endpoint": fake_model("not json".to_owned(), None) }),
        )
        .unwrap();
    assert_eq!(code(r.propose(json!({}))), ErrorCode::ContractInvalid);

    // Unreachable: a port that was just released.
    let gone = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let status = r
        .state
        .configure_local_model(json!({ "enabled": true, "endpoint": format!("http://{gone}") }))
        .unwrap();
    assert_eq!(status.state, LocalModelState::Unreachable);
    assert_eq!(
        code(r.propose(json!({ "engine": "local_model" }))),
        ErrorCode::LocalModelUnavailable
    );
    assert_eq!(
        r.propose(json!({})).unwrap().proposal_source,
        Some(ProposalSource::Template)
    );
    // None of this changed what decides.
    assert_eq!(r.contracts().len(), 1);
}

#[test]
fn one_generation_at_a_time_and_cloud_requests_are_refused() {
    let r = rig();
    let (entered_tx, entered) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let endpoint = fake_model(model_reply(&r.root()), Some((entered_tx, release_rx)));
    r.state
        .configure_local_model(json!({ "enabled": true, "endpoint": endpoint }))
        .unwrap();
    let state = Arc::clone(&r.state);
    let first = std::thread::spawn(move || {
        state.generate_proposed_contract(
            json!({ "agentId": AGENT, "intent": "x", "engine": "local_model" }),
        )
    });
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        code(r.propose(json!({ "engine": "template" }))),
        ErrorCode::Conflict
    );
    // Nothing else waits on the running generation.
    assert_eq!(r.run("ls").effect, Effect::Allow);
    assert_eq!(r.contracts().len(), 1);
    release.send(()).unwrap();
    first.join().unwrap().unwrap();
    r.propose(json!({ "engine": "template" })).unwrap();

    for (extra, want) in [
        (
            json!({ "engine": "cloud_model", "cloudProvider": "anthropic" }),
            ErrorCode::ApprovalRequired,
        ),
        (
            json!({ "engine": "cloud_model" }),
            ErrorCode::InvalidArgument,
        ),
        (
            json!({ "cloudProvider": "anthropic" }),
            ErrorCode::InvalidArgument,
        ),
        (
            json!({ "intent": "x".repeat(4001) }),
            ErrorCode::InvalidArgument,
        ),
    ] {
        assert_eq!(code(r.propose(extra)), want);
    }
}

#[test]
fn only_the_newest_twenty_proposals_can_be_diffed() {
    let r = rig();
    let ids: Vec<String> = (0..21)
        .map(|_| r.propose(json!({ "engine": "template" })).unwrap().id)
        .collect();
    let diff = |id: &str| {
        r.state
            .calculate_permission_diff(json!({ "targetContractId": id }))
    };
    assert_eq!(code(diff(&ids[0])), ErrorCode::NotFound);
    diff(&ids[1]).unwrap();
    diff(&ids[20]).unwrap();
}

#[test]
fn audit_rows_hold_no_intent_resource_or_contract_name() {
    let r = rig();
    r.state
        .generate_proposed_contract(
            json!({ "agentId": AGENT, "intent": "fix PLANTEDINTENT", "engine": "template" }),
        )
        .unwrap();
    let mut req = create(&[("allow", "shell_exec", "PLANTEDPROGRAM")]);
    req["name"] = json!("PLANTEDNAME");
    req["intent"] = json!("PLANTEDINTENT");
    r.state.create_contract(req).unwrap();
    assert_eq!(r.run("PLANTEDPROGRAM PLANTEDARG").effect, Effect::Allow);
    let history = serde_json::to_string(&r.state.get_audit_history(json!({})).unwrap()).unwrap();
    assert!(history.contains("Contract activated."));
    let mut stored = history.into_bytes();
    for entry in std::fs::read_dir(r.scratch.0.join("data")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            stored.extend(std::fs::read(path).unwrap());
        }
    }
    let stored = String::from_utf8_lossy(&stored);
    assert!(!stored.contains("PLANTED"));
}

#[test]
fn an_ai_account_needs_consent_and_never_falls_back() {
    let r = rig();
    for engine in ["claude_code", "codex", "antigravity"] {
        for consent in [json!({}), json!({ "consentToSendIntent": false })] {
            let mut extra = consent;
            extra["engine"] = json!(engine);
            let e = r.propose(extra).unwrap_err();
            assert_eq!(e.code, ErrorCode::ApprovalRequired, "{engine}");
        }
        let e = r
            .propose(
                json!({ "engine": engine, "cloudProvider": "openai", "consentToSendIntent": true }),
            )
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidArgument, "{engine}");
    }
    // Consent alone does not pick an account: the default stays local.
    let p = r.propose(json!({ "consentToSendIntent": true })).unwrap();
    assert_eq!(p.proposal_source, Some(ProposalSource::Template));
}

/// Keys in memory, so no test touches the system keychain.
#[derive(Clone, Default)]
struct Memory(Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>);

impl KeyStore for Memory {
    fn get(&self, account: &str) -> Result<Option<ApiKey>, StoreError> {
        let text = self.0.lock().unwrap().get(account).cloned();
        Ok(text.and_then(|text| ApiKey::new(text.into())))
    }
    fn set(&self, account: &str, key: &ApiKey) -> Result<(), StoreError> {
        let mut keys = self.0.lock().unwrap();
        keys.insert(account.to_owned(), key.expose().to_owned());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<(), StoreError> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

/// No provider is ever enabled with a key here, so nothing is sent anywhere.
#[test]
fn a_cloud_key_is_stored_and_appears_nowhere_else() {
    const KEY: &str = "PLANTEDKEY-synthetic-0001";
    let r = rig();
    let store = Memory::default();
    let state = AppState::new(Some(r.hook.authorizer.clone()))
        .with_audit(Arc::clone(&r.audit))
        .with_cloud_key_store(Box::new(store.clone()));
    let configure = |enabled: bool, key: Option<&str>, consent: bool| {
        let mut req =
            json!({ "provider": "openai", "enabled": enabled, "consentToSendIntent": consent });
        if let Some(key) = key {
            req["apiKey"] = json!(key);
        }
        state.configure_cloud_model(req)
    };
    let draft = || {
        state.generate_proposed_contract(json!({
            "agentId": AGENT, "intent": "run the tests",
            "engine": "cloud_model", "cloudProvider": "openai",
        }))
    };

    let mut shown = String::new();
    let saved = configure(false, Some(KEY), false).unwrap();
    assert!(saved.key_configured && saved.consented_at.is_none());
    shown += &serde_json::to_string(&saved).unwrap();
    assert_eq!(store.0.lock().unwrap()["openai"], KEY);
    for refused in [
        configure(true, Some(KEY), false),
        configure(false, Some("PLANTEDKEY with space"), false),
        state.configure_cloud_model(json!({ "provider": "openai", "apiKey": KEY })),
        draft().map(|_| unreachable!()),
    ] {
        shown += &format!("{:?}", refused.unwrap_err());
    }
    shown += &serde_json::to_string(&state.get_cloud_model_status().unwrap()).unwrap();
    let cleared = state
        .clear_cloud_key(json!({ "provider": "openai" }))
        .unwrap();
    assert!(!cleared.key_configured && store.0.lock().unwrap().is_empty());
    // Enabled without a key: nothing to send, and not ready.
    shown += &serde_json::to_string(&configure(true, None, true).unwrap()).unwrap();
    assert_eq!(code(draft()), ErrorCode::InvalidArgument);
    configure(false, Some(KEY), false).unwrap();

    shown += &serde_json::to_string(&state.get_audit_history(json!({})).unwrap()).unwrap();
    let report = state
        .export_evidence_report(json!({ "format": "json" }))
        .unwrap();
    shown += &serde_json::to_string(&report).unwrap();
    let mut stored = shown.into_bytes();
    let mut folders = vec![r.scratch.0.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                folders.push(entry.path());
            } else if entry.file_type().unwrap().is_file() {
                stored.extend(std::fs::read(entry.path()).unwrap());
            }
        }
    }
    assert!(!String::from_utf8_lossy(&stored).contains("PLANTEDKEY"));
}

/// Manual: uses the Claude Code and Codex sign-ins on this machine and sends them a synthetic intent.
#[test]
#[ignore = "manual: needs signed-in claude and codex, and uses the account's quota"]
fn live_ai_accounts_draft_a_contract_the_hook_then_uses() {
    for (engine, source) in [
        ("claude_code", ProposalSource::ClaudeCode),
        ("codex", ProposalSource::Codex),
    ] {
        let r = rig();
        assert_eq!(r.write("src/main.rs").effect, Effect::Deny);
        let started = Instant::now();
        let p = r
            .propose(json!({
                "engine": engine,
                "consentToSendIntent": true,
                "intent": "Fix a bug in this Rust project: read and edit files in the workspace and run cargo.",
            }))
            .unwrap();
        println!("{engine}: {} rules, {:?}", p.rules.len(), started.elapsed());
        assert_eq!(p.status, ContractStatus::Proposed);
        assert_eq!(p.proposal_source, Some(source));
        assert_eq!(
            r.write("src/main.rs").effect,
            Effect::Deny,
            "a proposal changes nothing"
        );
        r.state.create_contract(accept(&p)).unwrap();
        assert_eq!(r.write("src/main.rs").effect, Effect::Allow);
        assert_eq!(r.write(".claude/settings.json").effect, Effect::Deny);
        assert_eq!(r.run("curl https://example.com").effect, Effect::Deny);
    }
}

#[test]
fn app_status_reports_the_configured_model_without_calling_it() {
    let state = AppState::new(None);
    let model = state.get_app_status().local_model;
    assert_eq!(model.state, LocalModelState::Disabled);
    assert_eq!(model.endpoint, "http://127.0.0.1:1234");

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    // The server answers the one probe that configuring makes, then stays silent.
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 4096]).unwrap();
        let body = r#"{"data":[{"id":"synthetic-model"}]}"#;
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(reply.as_bytes()).unwrap();
        listener
    });
    let request = json!({ "enabled": true, "endpoint": endpoint, "modelName": "synthetic-model" });
    let configured = state.configure_local_model(request).unwrap();
    assert_eq!(configured.state, LocalModelState::Ready);
    let listener = server.join().unwrap();
    listener.set_nonblocking(true).unwrap();
    assert_eq!(state.get_app_status().local_model, configured);
    assert!(listener.accept().is_err(), "no network call");

    state
        .configure_local_model(json!({ "enabled": false }))
        .unwrap();
    let model = state.get_app_status().local_model;
    assert_eq!(model.state, LocalModelState::Disabled);
    assert_eq!(model.endpoint, endpoint);
}
