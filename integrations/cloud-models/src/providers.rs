//! What differs between the three providers: addresses, the request body and where the text is.

use sentinel_ollama::{SYSTEM_PROMPT, strict_schema};
use sentinel_types::CloudProvider;
use serde_json::{Value, json};

/// The account name in the keychain.
pub(crate) fn name(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::Anthropic => "anthropic",
        CloudProvider::Openai => "openai",
        CloudProvider::Gemini => "gemini",
    }
}

/// Fixed in code. The UI can never name a host.
pub(crate) fn host(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::Anthropic => "https://api.anthropic.com",
        CloudProvider::Openai => "https://api.openai.com",
        CloudProvider::Gemini => "https://generativelanguage.googleapis.com",
    }
}

pub(crate) fn default_model(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::Anthropic => "claude-haiku-5-5",
        CloudProvider::Openai => "gpt-6-luna",
        CloudProvider::Gemini => "gemini-3.5-flash-lite",
    }
}

/// Lists models: checks the key without using any tokens.
pub(crate) fn check_path(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::Anthropic | CloudProvider::Openai => "/v1/models",
        CloudProvider::Gemini => "/v1beta/models?pageSize=1",
    }
}

/// The path and body of one draft. `model` is already validated, as it goes into a Gemini path.
pub(crate) fn draft_request(provider: CloudProvider, model: &str, user: &str) -> (String, Value) {
    match provider {
        CloudProvider::Anthropic => (
            "/v1/messages".to_owned(),
            json!({
                "model": model,
                "max_tokens": 8192,
                "system": SYSTEM_PROMPT,
                "messages": [{"role": "user", "content": user}],
                "output_config": {"format": {"type": "json_schema", "schema": strict_schema()}},
            }),
        ),
        CloudProvider::Openai => (
            "/v1/responses".to_owned(),
            json!({
                "model": model,
                "instructions": SYSTEM_PROMPT,
                "input": user,
                "store": false,
                "text": {"format": {
                    "type": "json_schema",
                    "name": "contract_proposal",
                    "schema": strict_schema(),
                    "strict": true,
                }},
            }),
        ),
        CloudProvider::Gemini => (
            format!("/v1beta/models/{model}:generateContent"),
            json!({
                "systemInstruction": {"parts": [{"text": SYSTEM_PROMPT}]},
                "contents": [{"role": "user", "parts": [{"text": user}]}],
                "generationConfig": {
                    "responseMimeType": "application/json",
                    "responseJsonSchema": strict_schema(),
                },
            }),
        ),
    }
}

/// The model's text, only from an answer that finished normally. A refusal, a cut-off answer or
/// an unknown shape is `None`.
pub(crate) fn answer_text(provider: CloudProvider, body: &[u8]) -> Option<String> {
    let body: Value = serde_json::from_slice(body).ok()?;
    let text: String = match provider {
        CloudProvider::Anthropic => {
            if body["stop_reason"] != "end_turn" {
                return None;
            }
            body["content"]
                .as_array()?
                .iter()
                .filter(|block| block["type"] == "text")
                .filter_map(|block| block["text"].as_str())
                .collect()
        }
        CloudProvider::Openai => {
            if body["status"] != "completed" {
                return None;
            }
            let parts: Vec<&Value> = body["output"]
                .as_array()?
                .iter()
                .filter(|item| item["type"] == "message")
                .filter_map(|item| item["content"].as_array())
                .flatten()
                .collect();
            if parts.iter().any(|part| part["type"] == "refusal") {
                return None;
            }
            parts
                .iter()
                .filter(|part| part["type"] == "output_text")
                .filter_map(|part| part["text"].as_str())
                .collect()
        }
        CloudProvider::Gemini => {
            let candidate = &body["candidates"][0];
            if !body["promptFeedback"]["blockReason"].is_null()
                || candidate["finishReason"] != "STOP"
            {
                return None;
            }
            candidate["content"]["parts"]
                .as_array()?
                .iter()
                .filter(|part| part["thought"] != true)
                .filter_map(|part| part["text"].as_str())
                .collect()
        }
    };
    (!text.is_empty()).then_some(text)
}

/// True when a failed answer says the key is the problem. Nothing else is read from it.
pub(crate) fn key_refused(provider: CloudProvider, status: u16, body: &[u8]) -> bool {
    match provider {
        CloudProvider::Anthropic | CloudProvider::Openai => status == 401,
        CloudProvider::Gemini => {
            matches!(status, 400 | 403)
                && serde_json::from_slice::<Value>(body).is_ok_and(|body| {
                    body["error"]["details"].as_array().is_some_and(|details| {
                        details.iter().any(|detail| {
                            detail["reason"]
                                .as_str()
                                .is_some_and(|reason| reason.starts_with("API_KEY"))
                        })
                    })
                })
        }
    }
}
