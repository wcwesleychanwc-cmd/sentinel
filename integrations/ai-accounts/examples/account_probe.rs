//! One real draft with a synthetic workspace. It uses your subscription.
//! `cargo run -p sentinel-ai-accounts --example account_probe -- <claude|codex|agy> <1|2|3>`
//! Prints the verdict, rule count and seconds only, never account details or model text.

use std::time::Instant;

use sentinel_ai_accounts::Account;
use sentinel_types::{AiAccountProvider, GenerateProposedContractRequest};

const INTENTS: [&str; 3] = [
    "Fix a typo in the README and run the tests with npm.",
    "Add a date helper under src and a unit test for it under tests. Do not touch the CI folder.",
    "Summarise the documentation in docs without changing any file.",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let provider = match args.first().map(String::as_str) {
        Some("claude") => AiAccountProvider::ClaudeCode,
        Some("codex") => AiAccountProvider::Codex,
        Some("agy") => AiAccountProvider::Antigravity,
        _ => return println!("usage: account_probe <claude|codex|agy> <1|2|3>"),
    };
    let number: usize = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(1);
    let account = Account::new(provider);
    let status = account.status(None, "2026-01-01T00:00:00Z");
    println!("state: {:?}", status.state);
    let request = GenerateProposedContractRequest {
        agent_id: "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0A".to_owned(),
        intent: INTENTS[number.clamp(1, 3) - 1].to_owned(),
        engine: None,
        cloud_provider: None,
        consent_to_send_intent: Some(true),
    };
    let mut next = 0;
    let started = Instant::now();
    let result = account.propose(
        &request,
        "/ws/sentinel-probe",
        &mut |prefix| {
            next += 1;
            format!("{prefix}{next}")
        },
        "2026-01-01T00:00:00Z",
    );
    let seconds = started.elapsed().as_secs_f32();
    match result {
        Ok(contract) => println!("valid: {} rules in {seconds:.1} s", contract.rules.len()),
        // Fixed error text and validator paths only.
        Err(error) => println!(
            "invalid: {:?} {} {:?} in {seconds:.1} s",
            error.code, error.message, error.details
        ),
    }
}
