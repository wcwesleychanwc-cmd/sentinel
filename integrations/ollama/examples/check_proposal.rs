//! Test stand-in (not a product path): reads model text on stdin and runs `parse_proposal` on it.
//! Prints a verdict only. The model text is never printed. Exit 0 when valid, 1 when rejected.
//!
//! Usage: `check_proposal <workspace_root>`

use std::io::Read;

use sentinel_ollama::parse_proposal;
use sentinel_types::{Effect, GenerateProposedContractRequest};

const SYNTHETIC_AGENT: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const SYNTHETIC_TIME: &str = "2026-12-20T00:00:00Z";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, root] = args.as_slice() else {
        eprintln!("usage: check_proposal <workspace_root>");
        std::process::exit(2);
    };
    let mut text = String::new();
    if std::io::stdin().read_to_string(&mut text).is_err() {
        println!("rejected: internal stdin could not be read");
        std::process::exit(1);
    }

    let req = GenerateProposedContractRequest {
        agent_id: SYNTHETIC_AGENT.to_owned(),
        intent: String::new(),
        engine: None,
        cloud_provider: None,
        consent_to_send_intent: None,
    };
    let mut n = 0u64;
    let mut ids = |prefix: &str| {
        n += 1;
        format!("{prefix}{n:026}")
    };
    match parse_proposal(&text, &req, root, &mut ids, SYNTHETIC_TIME) {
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
            std::process::exit(1);
        }
    }
}
