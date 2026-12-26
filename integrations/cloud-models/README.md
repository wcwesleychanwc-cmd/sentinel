# sentinel-cloud-models (draft a contract with your own API key)

**Advisory only. Not protection.** An extra option, off by default. Signing in to Claude Code, Codex or Google Antigravity (`integrations/ai-accounts`) is the main way and needs no key. Anthropic, OpenAI and Google Gemini are supported. The result is `proposed`, passes the same validation as the local model and is never active until you confirm it through `create_contract`.

**Not tested with the live services.** The request and answer shapes follow each provider's documentation and are tested only against a local stub with synthetic keys.

## Rules

- A provider is used only after you save a key, turn it on and consent, and only when a request names `engine: cloud_model` with that provider. It is never a fallback. Turning it off takes effect at once.
- Settings are held in memory, so every provider is off again after a restart.
- The key is kept only in the macOS Keychain or Windows Credential Manager (service `dev.sentinel.desktop.cloud`, account = provider name). It is never returned, logged, written to a file, or put in an error, event or report. Linux is not supported yet.
- In memory the key is wiped after use. Copies made by the webview, the command layer and the HTTP library are not.
- Sent: the fixed instruction, your task text and the proposal schema. The workspace path is replaced with `/workspace`. The key check sends the key to `GET /v1/models` (Gemini: `/v1beta/models?pageSize=1`) and no text.
- HTTPS to hosts fixed in the code, certificates checked against the system's trusted roots, no redirects, 60 s per draft (10 s per check), 256 KiB per answer. Proxy environment variables are honoured. A provider's error text is never shown.
- The agent's operating system limits let it talk to the system security service (for Claude Code's sign-in). macOS asks before another program reads a key SENTINEL stored; do not allow that.

Default models: `claude-haiku-5-5`, `gpt-6-luna`, `gemini-3.5-flash-lite`. Using a key may cost money and is subject to the provider's terms.

## Dependencies added

To be listed in `THIRD_PARTY_NOTICES.md`.

| Crate | Version | Licence |
|-------|---------|---------|
| keyring (macOS and Windows) | 3.6.3 | MIT OR Apache-2.0 |
| ureq | 3.6.0 | MIT OR Apache-2.0 |
| rustls (provider `aws-lc-rs`) | 0.23.49 | Apache-2.0 OR ISC OR MIT |
| aws-lc-rs, aws-lc-sys (transitive) | 1.20.0, 0.48.0 | ISC, Apache-2.0, MIT and BSD-3-Clause |
| rustls-native-certs | 0.8.5 | Apache-2.0 OR ISC OR MIT |
| zeroize | 1.9.2 | Apache-2.0 OR MIT |

reqwest, already in `Cargo.lock` through Tauri, is not used: its rustls features bring `webpki-root-certs` (CDLA-Permissive-2.0), which [deny.toml](../../deny.toml) does not allow.
