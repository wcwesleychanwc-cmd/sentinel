//! Test stand-in (not a product path): prints an OpenAI-compatible `/v1/chat/completions` body that
//! carries the same system prompt and user message as `propose`.
//!
//! Usage: `print_prompt <model> <workspace_root> <intent>`

use sentinel_ollama::{SYSTEM_PROMPT, user_message};
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, model, root, intent] = args.as_slice() else {
        eprintln!("usage: print_prompt <model> <workspace_root> <intent>");
        std::process::exit(2);
    };
    let body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": SYSTEM_PROMPT},
            {"role": "user", "content": user_message(root, intent)},
        ],
        "response_format": {"type": "json_object"},
        "temperature": 0,
    });
    println!("{body}");
}
