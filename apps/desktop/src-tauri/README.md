# SENTINEL desktop shell (Tauri 2)

`P3-D1-03`. A thin shell: it opens the frontend and hosts the real approval backend. **Simulated, not protection.** The session is a fixed simulated one, nothing is enforced, and `get_app_status` reports every capability as `unsupported` and unverified. No Tauri plugins are used.

## What is real and what is not

| | State |
|--|--|
| Approvals from the Claude Code hook (`sentinel-hook`) | Real code path. `require_approval` blocks the hook until you resolve it here or the window (120 s) ends. Provenance is `simulated` because there is no session lifecycle yet |
| `get_app_status`, `list_approvals`, `resolve_approval` | Backed by `sentinel-core` and `sentinel-ipc` |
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

Without both variables, or with an invalid or non-`active` contract, the hook server does not start and the reason goes to stderr. The app still opens, `get_app_status` works, and the approval commands return `transport_unavailable`.

## Files and cleanup

The socket and token file are created in `<temp dir>/sentinel-<uid>/` as `hook.sock` and `hook.token`. The directory is created with mode 0700 and refused if another user owns it or others can read it. Both files are mode 0600. The app refuses to start the server if either file already exists, and prints the two paths (never the token) to stderr. It removes the files it created on a clean exit. After a crash or `kill -9` they stay, so delete them before the next start.

Point the hook at it with the paths printed on stderr: `SENTINEL_SOCKET=<socket path>` and `SENTINEL_SESSION_TOKEN="$(cat <token file>)"`. Then register `sentinel-hook` as in [integrations/claude-code/README.md](../../../integrations/claude-code/README.md).

## Approval list

`list_approvals` returns every pending approval and the newest 50 that are no longer pending (approved, denied or expired), oldest first. History lives in memory and is lost on exit.

## Checks

```sh
cargo test -p sentinel-desktop
```
