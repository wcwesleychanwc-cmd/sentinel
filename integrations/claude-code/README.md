# sentinel-hook (Claude Code PreToolUse hook)

`P3-D1-02`. **The hook alone is not verified protection.** This is a library plus binary with tests. The desktop app hosts the server it talks to. On macOS the app can also start Claude Code itself, with this hook registered and operating system limits around it. If you register the hook yourself, as below, the session is simulated and has no such limits. Recorded runs inside Claude Code: [in a session SENTINEL started](live/RESULTS-2026-12-24-session.md), [with the app](live/RESULTS-2026-12-23-app.md), and earlier with the dev-only server ([first run](live/RESULTS-2026-12-20.md), [approvals](live/RESULTS-2026-12-21-approvals.md)).

## Register

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "*",
        "hooks": [
          { "type": "command", "command": "/path/to/sentinel-hook", "timeout": 150, "onFailure": "block" }
        ]
      }
    ]
  }
}
```

`onFailure: "block"` is required: without it Claude Code lets the call proceed when the hook crashes, times out or exits with another code. Keep the settings `timeout` (seconds) above the hook's own timeout. A `require_approval` rule makes the call block while the backend waits for a human decision (up to the 120 s approval window), so the settings `timeout` must be at least the window plus a margin (150 is safe), or Claude Code kills the hook and blocks the call.

## Environment

| Variable | Required | Meaning |
|----------|----------|---------|
| `SENTINEL_SOCKET` | yes | Unix socket path of the backend |
| `SENTINEL_SESSION_TOKEN` | yes | Per-session secret sent to the backend |
| `SENTINEL_HOOK_TIMEOUT_MS` | no | Default and cap 130000 (approval window 120 s plus margin). Lower it only if no rule needs approval |

## Tool mapping

| Tool | Action kind | Resource |
|------|-------------|----------|
| Read | file_read | `file_path` |
| Glob, Grep | file_read | `path`, default `cwd` |
| Write, Edit | file_write | `file_path` |
| NotebookEdit | file_write | `notebook_path` |
| Bash | shell_exec | the command (backend reduces it to a program name and denies chaining or substitution characters) |
| WebFetch | network_connect | `host:port` (default port 443 for https and for http, which Claude Code upgrades to https; an explicit port is kept as written; `http` with port 80, userinfo, IPv6 and other schemes deny) |
| `mcp__<server>__<tool>` | mcp_call | `server/tool` (split at the first `__`) |
| TodoWrite | none | exit 0 without asking (no side effects) |
| ToolSearch | none | exit 0 without asking. It only loads tool definitions, which Claude Code needs before it can call an MCP tool; the call itself is still checked |
| Agent, Task | none | exit 0 without asking when `isolation` is absent, null or `worktree` (the agent's own tool calls pass through the hook); any other value is denied, because a remote agent runs where this local hook does not apply |
| anything else, including WebSearch | none | deny |

## Protected settings

The backend denies every write to a `.claude` directory in the workspace, whatever the contract says, because the hook is registered there. It also follows a symlinked `.claude` or settings file. This covers Write, Edit and NotebookEdit. A shell program your contract allows can still change these files.

## Protocol

One connection, one line each way, newline-delimited JSON, at most 64 KiB, unknown fields rejected.

Request: `{"version":1,"sessionToken","toolName","actionKind","rawResource","cwd","toolUseId"}`.
Response: `{"version":1,"effect":"allow"|"deny"|"require_approval","reason","guidance"?}`.

Allow exits 0 with no output; it never emits `permissionDecision: "allow"`, so it cannot widen Claude's own rules. Deny exits 2 with the reason on stderr. The backend answers `require_approval` rules only after the decision: `allow` if approved in time, otherwise `deny` (denied or expired). A `require_approval` reply reaching the hook is a protocol error and exits 2.

## Fail closed

Every row exits 2. Tests are in `tests/hook.rs` unless noted.

| Failure | Test |
|---------|------|
| `SENTINEL_SOCKET` missing | `missing_socket_env_exits_2` |
| `SENTINEL_SESSION_TOKEN` missing | `missing_token_env_exits_2` |
| No listener on the socket | `no_listener_exits_2` |
| Backend never answers | `silent_server_times_out_with_exit_2` |
| Garbage response | `garbage_response_exits_2` |
| Response without newline | `response_without_newline_exits_2` |
| Response over 64 KiB | `oversized_response_exits_2` |
| Version mismatch | `wrong_version_exits_2` |
| Unknown effect or extra response field | `unknown_effect_exits_2`, `unknown_response_field_exits_2` |
| Bad session token (backend denies) | `e2e_bad_token_denied` |
| Malformed or incomplete stdin | `malformed_stdin_exits_2` |
| Stdin over 1 MiB | `oversized_stdin_exits_2` |
| Unmapped tool | `unmapped_tool_exits_2_even_if_backend_would_allow`, mapping unit tests |
| `require_approval` | `backend_require_approval_exits_2` |
| Panic | `catch_unwind` in `main` (not separately tested) |
| Windows | always denies: named pipe not implemented |
