# sentinel-ollama (local model client)

`P6-D1-03`. **Advisory only. Not protection.** This client asks a local model server for a contract proposal. The proposal is `proposed` and is never active until the user confirms it through `create_contract`. Protection works with the model off.

It speaks two local dialects: **Ollama**, and **OpenAI-compatible** servers such as **LM Studio**. Both are loopback only, and in both nothing leaves the machine.

**Status: tried with two real models.** On December 23, LM Studio on a PC with an 8 GB graphics card drafted three made-up tasks. `meta-llama-3.1-8b-instruct` gave 1 valid draft and `google/gemma-3-4b` gave 2; the rest broke a rule and were rejected. Drafts took 2 to 5 seconds once the model was loaded. A small sample, not a benchmark. The Ollama dialect has not been run against a real model, and the automated tests use fake servers. The Groq probe below is a one-off check of the prompt and parser with two hosted models.

## What it does

`Server` is one local model server: a `Dialect`, a loopback endpoint (scheme, host and port only) and a `read_timeout`.

- `Server::new(dialect, endpoint)`, then `status(model_name, now)`: returns a `LocalModelStatus` with `authority: advisory` and `provenance: real`.
  - `Dialect::Ollama`: `GET /api/tags`. A name without a tag matches `:latest`.
  - `Dialect::OpenAiCompatible`: `GET /v1/models`. Ids are matched exactly.
- `Server::propose(model, req, workspace_root, ids, now)`: returns a `SecurityContract` with `status: proposed`, `defaultEffect: deny` and `proposalSource: local_model`.
  - `Dialect::Ollama`: `POST /api/generate` with `stream: false` and `format: "json"`.
  - `Dialect::OpenAiCompatible`: `POST /v1/chat/completions` with `temperature: 0`, `stream: false` and a `json_schema` response format. The schema is the proposal shape. It is sent as `{"type": "json_schema", "json_schema": {"name": "contract_proposal", "schema": ...}}`. The `strict` field is omitted. `json_object` is not used, because LM Studio documents only `json_schema`.
- `Server::disabled_status(model_name, now)`: the `disabled` status, with no network call.
- `status(endpoint, model_name, now)`, `propose(endpoint, model, ...)` and `disabled_status(endpoint, ...)`: the same as the Ollama dialect, for existing callers.
- `parse_proposal(model_text, req, workspace_root, ids, now)`: everything after the transport (schema, caps, containment, `validate_contract`). Public so any server can reuse it.
- `SYSTEM_PROMPT` and `user_message(workspace_root, intent)`: the prompt pieces.

The request carries only the fixed system instruction, the intent text, the workspace root and the model name. Nothing else from the machine is sent.

## Advisory by design

- The model can set only `name` and `rules` (`effect`, `actionKind`, `resource`, `description`). Any other field, including `status`, `defaultEffect`, ids, `provenance` and `proposalSource`, is rejected.
- Every rule passes `validate_contract` from `sentinel-contracts`. One bad rule rejects the whole proposal.
- File rules (`file_read`, `file_write`, `file_delete`) must name the workspace root or a path below it, compared on whole `/` segments. A rule outside the root is rejected whatever its effect. Network, shell and MCP rules are left to validation and human review.
- The crate does not depend on `sentinel-policy` or `sentinel-ipc`, so it cannot make a decision. It depends on `sentinel-types` and `sentinel-contracts`, and `sentinel-contracts` in turn compiles the pure pattern grammar from `sentinel-policy`.
- Model output and the intent text are never logged. Error messages are fixed text and never echo model output.

## Loopback only

Both dialects accept only `http://` URLs with the host `127.0.0.1`, `localhost` or `[::1]`, with an optional port and no path. The default is `http://127.0.0.1:11434` for Ollama and `http://127.0.0.1:1234` for LM Studio. Any other URL returns `invalid_argument` without a network call. A URL such as `http://127.0.0.1:1234/v1` is refused, because the path is part of the request. Non-loopback use needs explicit user action, which is not designed yet.

## HTTP

The client uses the standard library. It sends HTTP/1.1 with `Connection: close` and reads `Content-Length` or `Transfer-Encoding: chunked` bodies. It accepts no TLS. Timeouts: 2 s to connect, and `read_timeout` (default 60 s) overall for each response. LM Studio's first call loads the model, so it can need more. A body over 256 KiB is rejected.

## Error codes

| Situation | Code |
|-----------|------|
| Endpoint not loopback, workspace root invalid, agent id invalid, intent over 4000 characters | `invalid_argument` |
| Server unreachable, timeout, non-2xx (for example model not pulled), bad HTTP framing | `local_model_unavailable` |
| Reply without the expected fields (Ollama `response`; OpenAI-compatible `choices[0].message.content`, or `content` null or no choices) | `local_model_unavailable` |
| Response body over 256 KiB | `contract_invalid` |
| Output that is not JSON, has unknown fields or unknown enum values, or exceeds a size limit (name 120, rules 50, description 200 characters) | `contract_invalid` |
| File rule outside the workspace root | `contract_invalid`, with `details.errors` path `rules[N].resource` |
| Output that fails `validate_contract` | `contract_invalid`, with `details.errors` paths |

The intent limit is `sentinel_contracts::MAX_INTENT_CHARS` (4000), the same limit `create_contract` uses.

`status` never fails. It reports `unreachable` for a connect failure or timeout, `not_installed` when the server answers but the model is not installed, and `error` for bad HTTP or JSON or a non-loopback endpoint.

For OpenAI-compatible output, a leading `<think>...</think>` block is removed before parsing. Only a leading block is removed. An unclosed block is not guessed at, so it fails the parser with `contract_invalid`. Other lenient handling is not done.

## LM Studio (OpenAI-compatible)

1. Install LM Studio (Developer2 tested 0.4.20 on Windows 11) and download a model. Suggested: `meta-llama-3.1-8b-instruct` (default) or `google/gemma-3-4b` (a faster fallback). Avoid `deepseek-r1-distill-llama-8b`, which emits a long think block.
2. Open the **Developer** tab, start the local server, and check that it listens on `127.0.0.1:1234`. Load the model. LM Studio's first call can take a while.
3. Run the probe below, or call `Server::new(Dialect::OpenAiCompatible, "http://127.0.0.1:1234")`.

Nothing leaves the machine. The server is bound to loopback, and the crate refuses any other host.

## Windows and macOS probe

`examples/local_probe.rs` runs `status`, then `propose`, and prints verdicts only. It never prints model text. It works on Windows and macOS.

```sh
cargo run -p sentinel-ollama --example local_probe -- --dialect openai --endpoint http://127.0.0.1:1234 --model meta-llama-3.1-8b-instruct
cargo run -p sentinel-ollama --example local_probe -- --dialect ollama --model llama3.2
```

Options:

- `--dialect ollama|openai` (default `ollama`).
- `--endpoint URL` (default `http://127.0.0.1:11434` for Ollama, `http://127.0.0.1:1234` for OpenAI-compatible).
- `--model NAME` (default `llama3.2` for Ollama, `meta-llama-3.1-8b-instruct` for OpenAI-compatible).
- `--intent TEXT` (default: read and edit files, run `git status`, never read `.env` files).
- `--root PATH` (default `/ws/sentinel-probe`). The contracts grammar accepts only POSIX absolute paths, so a Windows path such as `C:\proj` is refused with `invalid_argument`. The default is a synthetic string used only in the proposal. It is never read from disk, so the probe works on Windows with the default root.
- `--timeout-secs N` (default 60).

Output:

```text
status: ready
valid: 3 rules (allow 1, deny 1, require_approval 1), proposalSource=local_model status=proposed
elapsed: status 0.0s, propose 2.4s
```

The status line is `ready`, `not_installed`, `unreachable`, `error` or `disabled`. The verdict is either `valid: ...` or `rejected: <code> <message>`. Exit codes: 0 valid, 1 rejected or unavailable, 2 usage error.

## Try it with a real Ollama

```sh
ollama pull llama3.2
ollama serve        # listens on 127.0.0.1:11434 by default
cargo test -p sentinel-ollama
```

The tests above do not need a model server. To run a live check, use the probe above, with a model you have pulled.

## Groq probe (test stand-in, not a product feature)

`scripts/groq-probe.sh` runs the same prompt and parser against a hosted model, to check the prompt and parser on a real model. It is a development tool only.

- **Groq is a cloud service.** The intent text and the workspace root leave the machine, and the request goes to `api.groq.com`. This is not the local-only product path. Nothing in the app calls it, and the product's optional cloud providers (P6-D1-04) need their own consent flow.
- The key is read from the macOS keychain entry `sentinel-cloud-groq` and sent to curl on stdin. It is not printed, logged or written to disk.
- Only a verdict is printed. The model text goes to a temporary file that is deleted on exit.
- Requires `python3` and the `security` tool (macOS). This script uses the `json_object` format, not the `json_schema` format above.

```sh
bash integrations/ollama/scripts/groq-probe.sh                        # openai/gpt-oss-20b
bash integrations/ollama/scripts/groq-probe.sh qwen/qwen3.8-27b
```

The verdict is `valid: N rules (allow a, deny b, require_approval c), proposalSource=local_model status=proposed` (exit 0) or `rejected: <code> <message>` (exit 1). The examples `print_prompt` and `check_proposal` do the request body and the check, and can be run on their own.

## Tests

`cargo test -p sentinel-ollama` runs the HTTP parsing, endpoint policy and timeout unit tests (`src/http.rs`), and the public-API tests against fake Ollama and OpenAI-compatible servers (`tests/ollama.rs`). All data is synthetic.
