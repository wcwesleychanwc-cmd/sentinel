//! Runs `status`, then `propose`, against a local model server and prints verdicts only. Model text is
//! never printed. Works on Windows and macOS (std only).
//!
//! Usage:
//!   cargo run -p sentinel-ollama --example local_probe -- --dialect openai --endpoint http://127.0.0.1:1234 --model meta-llama-3.1-8b-instruct
//!
//! Options (each takes a value):
//!   --dialect ollama|openai  ollama (default) or openai (LM Studio and other OpenAI-compatible servers)
//!   --endpoint URL          default http://127.0.0.1:11434 (ollama) or http://127.0.0.1:1234 (openai)
//!   --model NAME            default llama3.2 (ollama) or meta-llama-3.1-8b-instruct (openai)
//!   --intent TEXT           default: read and edit files, run git status, never read .env files
//!   --root PATH             default /ws/sentinel-probe. The contracts grammar accepts only POSIX
//!                           absolute paths, so a Windows path such as C:\proj is refused. The root is
//!                           used as a string in the proposal and is never read from disk.
//!   --timeout-secs N        default 60. The first LM Studio call loads the model and can be slow.
//!
//! Exit: 0 valid proposal, 1 rejected or unavailable, 2 usage error.

use std::process::exit;
use std::time::{Duration, Instant};

use sentinel_ollama::{Dialect, Server};
use sentinel_types::{Effect, GenerateProposedContractRequest, LocalModelState};

const DEFAULT_INTENT: &str = "Let the agent read and edit files in this project and run git status, but never read .env files";
const DEFAULT_ROOT: &str = "/ws/sentinel-probe";
const HELP: &str = "Runs status, then propose, against a local model server. Prints verdicts only.

Usage: local_probe [--dialect ollama|openai] [--endpoint URL] [--model NAME] [--intent TEXT] [--root PATH] [--timeout-secs N]

  --dialect ollama|openai  ollama (default) or openai (LM Studio and other OpenAI-compatible servers)
  --endpoint URL          default http://127.0.0.1:11434 (ollama) or http://127.0.0.1:1234 (openai)
  --model NAME            default llama3.2 (ollama) or meta-llama-3.1-8b-instruct (openai)
  --intent TEXT           default: read and edit files, run git status, never read .env files
  --root PATH             default /ws/sentinel-probe. Only POSIX absolute paths are accepted by the
                          contracts grammar, so a Windows path such as C:\\proj is refused. The root is
                          used as a string in the proposal and is never read from disk.
  --timeout-secs N        default 60. The first LM Studio call loads the model and can be slow.

Exit: 0 valid proposal, 1 rejected or unavailable, 2 usage error.";
const SYNTHETIC_AGENT: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const SYNTHETIC_TIME: &str = "2026-12-20T00:00:00Z";

struct Args {
    dialect: Dialect,
    endpoint: Option<String>,
    model: Option<String>,
    intent: String,
    root: String,
    timeout_secs: u64,
}

fn usage() -> ! {
    eprintln!(
        "usage: local_probe [--dialect ollama|openai] [--endpoint URL] [--model NAME] \
         [--intent TEXT] [--root PATH] [--timeout-secs N]"
    );
    exit(2);
}

fn parse_args() -> Args {
    let mut args = Args {
        dialect: Dialect::Ollama,
        endpoint: None,
        model: None,
        intent: DEFAULT_INTENT.to_owned(),
        root: DEFAULT_ROOT.to_owned(),
        timeout_secs: 60,
    };
    let mut argv = std::env::args().skip(1);
    while let Some(flag) = argv.next() {
        if flag == "--help" || flag == "-h" {
            println!("{HELP}");
            exit(0);
        }
        let Some(value) = argv.next() else { usage() };
        match flag.as_str() {
            "--dialect" => {
                args.dialect = match value.as_str() {
                    "ollama" => Dialect::Ollama,
                    "openai" => Dialect::OpenAiCompatible,
                    _ => usage(),
                }
            }
            "--endpoint" => args.endpoint = Some(value),
            "--model" => args.model = Some(value),
            "--intent" => args.intent = value,
            "--root" => args.root = value,
            "--timeout-secs" => {
                args.timeout_secs = value
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .unwrap_or_else(|| usage())
            }
            _ => usage(),
        }
    }
    args
}

fn state_name(state: LocalModelState) -> &'static str {
    match state {
        LocalModelState::Disabled => "disabled",
        LocalModelState::NotInstalled => "not_installed",
        LocalModelState::Unreachable => "unreachable",
        LocalModelState::Ready => "ready",
        LocalModelState::Error => "error",
    }
}

fn main() {
    let args = parse_args();
    let (default_endpoint, default_model) = match args.dialect {
        Dialect::Ollama => ("http://127.0.0.1:11434", "llama3.2"),
        Dialect::OpenAiCompatible => ("http://127.0.0.1:1234", "meta-llama-3.1-8b-instruct"),
    };
    let endpoint = args.endpoint.as_deref().unwrap_or(default_endpoint);
    let model = args.model.as_deref().unwrap_or(default_model);
    let mut server = Server::new(args.dialect, endpoint);
    server.read_timeout = Duration::from_secs(args.timeout_secs);

    let started = Instant::now();
    let status = server.status(Some(model), SYNTHETIC_TIME);
    let status_secs = started.elapsed().as_secs_f64();
    println!("status: {}", state_name(status.state));

    let req = GenerateProposedContractRequest {
        agent_id: SYNTHETIC_AGENT.to_owned(),
        intent: args.intent,
        engine: None,
        cloud_provider: None,
        consent_to_send_intent: None,
    };
    let mut n = 0u64;
    let mut ids = |prefix: &str| {
        n += 1;
        format!("{prefix}{n:026}")
    };
    let started = Instant::now();
    let result = server.propose(model, &req, &args.root, &mut ids, SYNTHETIC_TIME);
    let propose_secs = started.elapsed().as_secs_f64();
    let valid = match result {
        Ok(contract) => {
            let count =
                |effect: Effect| contract.rules.iter().filter(|r| r.effect == effect).count();
            println!(
                "valid: {} rules (allow {}, deny {}, require_approval {}), proposalSource=local_model status=proposed",
                contract.rules.len(),
                count(Effect::Allow),
                count(Effect::Deny),
                count(Effect::RequireApproval),
            );
            true
        }
        Err(err) => {
            // Messages are fixed text. Paths name rule indexes, not model content.
            let code = serde_json::to_value(err.code)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            let paths: Vec<String> = err
                .details
                .as_ref()
                .and_then(|d| d.get("errors"))
                .and_then(|e| e.as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(|e| e.get("path").and_then(|p| p.as_str()).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if paths.is_empty() {
                println!("rejected: {code} {}", err.message);
            } else {
                println!("rejected: {code} {} (at {})", err.message, paths.join(", "));
            }
            false
        }
    };
    println!("elapsed: status {status_secs:.1}s, propose {propose_secs:.1}s");
    exit(if valid { 0 } else { 1 });
}
