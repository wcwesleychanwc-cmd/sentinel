# SENTINEL desktop shell (Tauri 2)

`P3-D1-03`. A thin shell: it opens the frontend, hosts the real approval backend, and starts Claude Code sessions on macOS. A session the app starts is real and runs inside operating system limits (see the table below). A session from the environment variables (`SENTINEL_CONTRACT`) is simulated, a new id each run, recorded as a `session` event, and cannot start Claude. `get_app_status` reports each capability with its status, and `verified` only where a test is linked. No Tauri plugins are used.

## What is real and what is not

| | State |
|--|--|
| Approvals from the Claude Code hook (`sentinel-hook`) | Real code path. `require_approval` blocks the hook until you resolve it here or the window (120 s) ends. Provenance is `real` for a session the app starts, and `simulated` for an environment start |
| `set_workspace`, `get_workspace`, `list_sessions`, `start_session`, `stop_session`, `subscribe_events` | Sessions on macOS (`src/sessions.rs`, `src/sessions/live.rs`, `src/launcher.rs`). `start_session` tries the operating system limits first and starts Claude in a Terminal window only if they hold. `stop_session` ends Claude. Other platforms return `unsupported_platform` |
| `get_app_status`, `list_approvals`, `resolve_approval` | Backed by `sentinel-core` and `sentinel-ipc` |
| `get_audit_history`, `export_evidence_report` | Backed by `sentinel-audit` (see Audit log below) |
| `list_contracts`, `revoke_permissions` | Backed by the loaded contract in `sentinel-ipc` (see Revoke below) |
| `list_agents`, `validate_contract`, `generate_proposed_contract`, `calculate_permission_diff`, `create_contract` | A confirmed create replaces the contract the hook is judged by, in memory; pending approvals are denied. After an environment start it binds a fresh simulated session. With a chosen folder no session is active until `start_session`. Audited first: no `contract` event, no change |
| `configure_local_model`, `get_local_model_status` | Loopback OpenAI-compatible server (default `http://127.0.0.1:1234`), disabled by default, settings in memory. Proposals are advisory; no cloud provider |
| `list_ai_accounts`, and the `claude_code` and `codex` proposal engines | Run the user's own signed-in Claude Code or Codex (see [ai-accounts](../../../integrations/ai-accounts/README.md)). Used only when named, with `consentToSendIntent: true`. macOS and Linux only |
| `run_safety_drill`, `tighten_contract` | A fixed list of attacks judged by the current contract: nothing is run. Tighten only adds `deny` rules, and `require_approval` rules for a command, site or tool already allowed by name, to that contract, in memory |
| `get_outside_content_lock`, `clear_outside_content_lock` | After an allowed web page or MCP tool, commands and new sites need approval until you clear it. Clearing is recorded first. In memory: it ends with the app |
| `get_rule_usage` | Which rules allowed actions have matched, from the audit log |
| Every other operation | `transport_unavailable` ("Not available in this build yet.") |
| Windows | The hook server does not start. Approval commands return `transport_unavailable` |

The hook socket has no approve command, on purpose: the agent can reach it and holds the token. Approvals are resolved only through the app's own commands.

## Run (macOS or Linux)

```sh
# 1. Build the frontend. This checks the bundle holds no mock data.
npx -y pnpm@12.30.1 --filter @sentinel/desktop build

# 2. An active contract whose rules name your workspace (see integrations/claude-code/live/README.md).
sed 's|/WORKSPACE|/absolute/path/to/workspace|g' integrations/claude-code/live/contract.example.json > /tmp/sentinel-contract.json

# 3. Start the app.
SENTINEL_CONTRACT=/tmp/sentinel-contract.json SENTINEL_WORKSPACE=/absolute/path/to/workspace \
  cargo run -p sentinel-desktop --features custom-protocol
```

`SENTINEL_WORKSPACE` must be an absolute path. `tauri dev` also works (`... --filter @sentinel/desktop tauri dev`), but it serves the Vite dev build, which uses the labelled mock transport. Use the steps above to see real approvals.

Without both variables, or with a non-`active` contract or one that fails `validate_contract`, the hook server does not start. The reason goes to stderr and into the `transport_unavailable` message ("SENTINEL is not connected to an agent: ..."). The app still opens and `get_app_status` works.

## Files and cleanup

The socket and token file are created in `<temp dir>/sentinel-<uid>/` as `hook.sock` and `hook.token`. The directory is created with mode 0700 and refused if another user owns it or others can read it. Both files are mode 0600. It prints the two paths (never the token) to stderr and removes the files it created on a clean exit. After a crash or `kill -9` they stay, and the next start replaces them: a socket of yours that refuses connections, and a token file of yours. While another instance runs, a second one does not start the server ("SENTINEL is already running"); `hook.sock.lock` in the same directory decides that and is never removed. Anything else at either path (another file type, a symlink, another owner) is refused and left in place.

Point the hook at it with the paths printed on stderr: `SENTINEL_SOCKET=<socket path>` and `SENTINEL_SESSION_TOKEN="$(cat <token file>)"`. Then register `sentinel-hook` as in [integrations/claude-code/README.md](../../../integrations/claude-code/README.md).

## Audit log and evidence reports

Every authenticated hook request's final decision (after any approval wait), and every approval opening and ending, is appended to a local SQLite log as a SecurityEvent. The event schema is in [INTERFACES.md](../../../INTERFACES.md): a `decision` event carries `details.decision` (a PolicyDecision), an `approval` event carries `{ approvalId, status }`. Events hold ids and enum values only: never the resource, command, prompt or token. A request refused for a bad protocol version or token is an `integration` warning with no details, not a decision; anyone who can reach the socket can add these.

| | Location |
|--|--|
| Audit log | `audit.sqlite` in the app data directory (macOS: `~/Library/Application Support/dev.sentinel.desktop/`), mode 0700 directory, mode 0600 file. Never in the repository |
| Evidence reports | `evidence/<report id>.json` or `.md` in the same directory, mode 0600 |
| Override | `SENTINEL_DATA_DIR=<dir>` replaces the app data directory (tests, demos) |

If the log cannot be opened, the hook server does not start (decisions must be recorded) and stderr says why; `get_audit_history` and the approval commands then return `transport_unavailable`. If a decision cannot be recorded (for example `audit.sqlite` was deleted or replaced after startup, which is checked before every write on macOS and Linux), stderr gets a line with no event content and the request is answered deny with reason "audit log unavailable"; a deny stays a deny. A failed approval notice or refusal warning is only logged, since neither grants anything. Failed writes are counted: the next successful write also records a `system` warning with the count, and reports covering that time say records are missing. The count is lost if the app exits before the log works again. A deleted or replaced log stays unwritable until restart. Reports are simulated while the session is simulated, say so in their header, and list every unverified capability and the uncovered paths. The report file does not contain its own local path.

## Revoke

`list_contracts` returns the current contract (at start, the loaded one) and up to 20 superseded ones that match the `status` and `agentId` filters; revoking a superseded one is `conflict`. `revoke_permissions` takes `{ contractId, ruleIds? }`: an unknown contract id is `not_found`, and the rule checks (allow rules only, no empty list, already revoked is `conflict`) come from `sentinel-contracts`. A successful revoke replaces the contract the hook server judges against before the command returns, so the next hook request sees it: a revoked allow rule denies with reason code `revoked`. A whole-contract revoke also moves the simulated session to `stopping` (every later request is denied) and denies any waiting approval at once. A request that already has its verdict is not changed. The revoke is in memory: the contract file is not edited, so a restart loads the original contract again.

Each revoke appends a `contract` event (`{ contractId, revokedRuleIds, status }`), and a whole revoke also a `session` event. If recording fails the revoke still stands (it only narrows access) and stderr gets a line without content. Without the hook server or the audit log, both commands return `transport_unavailable`.

## Approval list

`list_approvals` returns every pending approval and the newest 50 that are no longer pending (approved, denied or expired), oldest first. History lives in memory and is lost on exit.

## Checks

```sh
cargo test -p sentinel-desktop
```
