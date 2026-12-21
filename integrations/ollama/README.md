# sentinel-ollama (local model client)

`P6-D1-03`. **Advisory only. Not protection.** This client asks a local Ollama server for a contract proposal. The proposal is `proposed` and is never active until the user confirms it through `create_contract`. Protection works with the model off.

**Status: real-model run pending.** The tests use a fake Ollama server. The Groq probe below is a one-off check of the prompt and parser with two hosted models. Neither is a run against a local Ollama model.

## What it does

- `status(endpoint, model_name, now)`: `GET /api/tags`. Returns a `LocalModelStatus` with `authority: advisory` and `provenance: real`.
- `propose(endpoint, model, req, workspace_root, ids, now)`: `POST /api/generate` with `stream: false` and `format: "json"`. Returns a `SecurityContract` with `status: proposed`, `defaultEffect: deny` and `proposalSource: local_model`.
- `parse_proposal(model_text, req, workspace_root, ids, now)`: everything after the HTTP call (schema, caps, containment, `validate_contract`). Public so other model servers can reuse it.
- `disabled_status(endpoint, model_name, now)`: builds the `disabled` status without a network call.
- `SYSTEM_PROMPT` and `user_message(workspace_root, intent)`: the prompt pieces, public for other servers.

The request carries only a fixed system instruction, the intent text, the workspace root and the model name. Nothing else from the machine is sent.

## Advisory by design

- The model can set only `name` and `rules` (`effect`, `actionKind`, `resource`, `description`). Any other field, including `status`, `defaultEffect`, ids, `provenance` and `proposalSource`, is rejected.
- Every rule passes `validate_contract` from `sentinel-contracts`. One bad rule rejects the whole proposal.
- File rules (`file_read`, `file_write`, `file_delete`) must name the workspace root or a path below it, compared on whole `/` segments. A rule outside the root is rejected whatever its effect. Network, shell and MCP rules are left to validation and human review.
- The crate does not depend on `sentinel-policy` or `sentinel-ipc`, so it cannot make a decision. It depends on `sentinel-types` and `sentinel-contracts`, and `sentinel-contracts` in turn compiles the pure pattern grammar from `sentinel-policy`.
- Model output and the intent text are never logged. Error messages are fixed text and never echo model output.

## Loopback only

Only `http://` URLs with the host `127.0.0.1`, `localhost` or `[::1]` are accepted. The default is `http://127.0.0.1:11434`. Any other URL returns `invalid_argument` without a network call. Non-loopback use needs explicit user action, which is not designed yet.

## HTTP

The client uses the standard library. It sends HTTP/1.1 with `Connection: close` and reads `Content-Length` or `Transfer-Encoding: chunked` bodies. It accepts no TLS. Timeouts: 2 s to connect, 60 s overall for each response. A body over 256 KiB is rejected.

## Error codes

| Situation | Code |
|-----------|------|
| Endpoint not loopback, workspace root invalid, agent id invalid, intent over 4000 characters | `invalid_argument` |
| Server unreachable, timeout, non-2xx (for example model not pulled), bad HTTP framing | `local_model_unavailable` |
| Response body over 256 KiB | `contract_invalid` |
| Output that is not JSON, has unknown fields or unknown enum values, or exceeds a size limit (name 120, rules 50, description 200 characters) | `contract_invalid` |
| File rule outside the workspace root | `contract_invalid`, with `details.errors` path `rules[N].resource` |
| Output that fails `validate_contract` | `contract_invalid`, with `details.errors` paths |

The intent limit is `sentinel_contracts::MAX_INTENT_CHARS` (4000), the same limit `create_contract` uses.

`status` never fails. It reports `unreachable` for a connect failure or timeout, `not_installed` when the server answers but the model is not pulled, and `error` for bad HTTP or JSON or a non-loopback endpoint.

## Try it with a real Ollama

```sh
ollama pull llama3.2
ollama serve        # listens on 127.0.0.1:11434 by default
cargo test -p sentinel-ollama
```

The tests above do not need Ollama. To run a live check, call `status` and `propose` from a small program or the backend, with a model you have pulled, and confirm that the result passes `validate_contract`.

## Groq probe (test stand-in, not a product feature)

`scripts/groq-probe.sh` runs the same prompt and parser against a hosted model, to check the prompt and parser on a real model without a local Ollama. It is a development tool only.

- **Groq is a cloud service.** The intent text and the workspace root leave the machine, and the request goes to `api.groq.com`. This is not the local-only product path. Nothing in the app calls it, and the product's optional cloud providers (P6-D1-04) need their own consent flow.
- The key is read from the macOS keychain entry `sentinel-cloud-groq` and sent to curl on stdin. It is not printed, logged or written to disk.
- Only a verdict is printed. The model text goes to a temporary file that is deleted on exit.
- Requires `python3` and the `security` tool (macOS).

```sh
bash integrations/ollama/scripts/groq-probe.sh                        # openai/gpt-oss-20b
bash integrations/ollama/scripts/groq-probe.sh qwen/qwen3.8-27b
```

The verdict is `valid: N rules (allow a, deny b, require_approval c), proposalSource=local_model status=proposed` (exit 0) or `rejected: <code> <message>` (exit 1). The examples `print_prompt` and `check_proposal` do the request body and the check, and can be run on their own.

## Tests

`cargo test -p sentinel-ollama` runs the HTTP parsing, endpoint policy and timeout unit tests (`src/http.rs`) and the public-API tests against a fake server (`tests/ollama.rs`). All data is synthetic.
