# sentinel-ollama (local model client)

`P6-D1-03`. **Advisory only. Not protection.** This client asks a local Ollama server for a contract proposal. The proposal is `proposed` and is never active until the user confirms it through `create_contract`. Protection works with the model off.

**Status: real-model run pending.** The tests use a fake Ollama server. No test has run against a real model yet.

## What it does

- `status(endpoint, model_name, now)`: `GET /api/tags`. Returns a `LocalModelStatus` with `authority: advisory` and `provenance: real`.
- `propose(endpoint, model, req, workspace_root, ids, now)`: `POST /api/generate` with `stream: false` and `format: "json"`. Returns a `SecurityContract` with `status: proposed`, `defaultEffect: deny` and `proposalSource: local_model`.
- `disabled_status(endpoint, model_name, now)`: builds the `disabled` status without a network call.

The request carries only a fixed system instruction, the intent text, the workspace root and the model name. Nothing else from the machine is sent.

## Advisory by design

- The model can set only `name` and `rules` (`effect`, `actionKind`, `resource`, `description`). Any other field, including `status`, `defaultEffect`, ids, `provenance` and `proposalSource`, is rejected.
- Every rule passes `validate_contract` from `sentinel-contracts`. One bad rule rejects the whole proposal.
- The crate does not depend on `sentinel-policy` or `sentinel-ipc`, so it cannot make a decision. It depends on `sentinel-types` and `sentinel-contracts`, and `sentinel-contracts` in turn compiles the pure pattern grammar from `sentinel-policy`.
- Model output and the intent text are never logged. Error messages are fixed text and never echo model output.

## Loopback only

Only `http://` URLs with the host `127.0.0.1`, `localhost` or `[::1]` are accepted. The default is `http://127.0.0.1:11434`. Any other URL returns `invalid_argument` without a network call. Non-loopback use needs explicit user action, which is not designed yet.

## HTTP

The client uses the standard library. It sends HTTP/1.1 with `Connection: close` and reads `Content-Length` or `Transfer-Encoding: chunked` bodies. It accepts no TLS. Timeouts: 2 s to connect, 60 s overall for each response. A body over 256 KiB is rejected.

## Error codes

| Situation | Code |
|-----------|------|
| Endpoint not loopback, workspace root invalid, agent id invalid | `invalid_argument` |
| Server unreachable, timeout, non-2xx (for example model not pulled), bad HTTP framing | `local_model_unavailable` |
| Response body over 256 KiB | `contract_invalid` |
| Output that is not JSON, has unknown fields or unknown enum values, or exceeds a size limit (name 120, rules 50, description 200 characters) | `contract_invalid` |
| Output that fails `validate_contract` | `contract_invalid`, with `details.errors` paths |

`status` never fails. It reports `unreachable` for a connect failure or timeout, `not_installed` when the server answers but the model is not pulled, and `error` for bad HTTP or JSON or a non-loopback endpoint.

## Try it with a real Ollama

```sh
ollama pull llama3.2
ollama serve        # listens on 127.0.0.1:11434 by default
cargo test -p sentinel-ollama
```

The tests above do not need Ollama. To run a live check, call `status` and `propose` from a small program or the backend, with a model you have pulled, and confirm that the result passes `validate_contract`.

## Tests

`cargo test -p sentinel-ollama` runs the HTTP parsing, endpoint policy and timeout unit tests (`src/http.rs`) and the public-API tests against a fake server (`tests/ollama.rs`). All data is synthetic.
