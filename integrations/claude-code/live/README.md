# Live hook dev server (dev only)

`P3-D1-01`. A development-only backend for testing `sentinel-hook` against a running server. It is **simulated, not protection**: it decides from a synthetic contract, enforces nothing, and is not a release component. Unix only; on other platforms it prints `unsupported` and exits 1.

The server is `crates/sentinel-ipc/examples/dev_server.rs`. It is an example, so it is not built into any binary that ships.

## Run

1. Copy the contract and point it at a real workspace. Replace `/WORKSPACE` in every rule with an absolute path, and keep `"status": "active"`. The server refuses any other status.

   ```sh
   sed 's|/WORKSPACE|/absolute/path/to/workspace|g' integrations/claude-code/live/contract.example.json > /tmp/sentinel-dev-contract.json
   ```

2. Start the server from inside the workspace. It uses its working directory as the workspace, and the sandbox denies any path outside it, including through symlinks:

   ```sh
   cd /absolute/path/to/workspace
   cargo run --manifest-path /path/to/sentinel/Cargo.toml -p sentinel-ipc --example dev_server -- \
     --contract /tmp/sentinel-dev-contract.json \
     --socket /tmp/sentinel-dev.sock
   ```

   `--token-file` defaults to `<socket>.token`. The server creates the token file (mode 0600) and the socket (mode 0600). It refuses to start if either path already exists. The token is never printed.

## Point the hook at it

```sh
export SENTINEL_SOCKET=/tmp/sentinel-dev.sock
export SENTINEL_SESSION_TOKEN="$(cat /tmp/sentinel-dev.sock.token)"
```

Register `sentinel-hook` as described in [../README.md](../README.md). Then run Claude Code in the same shell environment.

## Stop and clean up

Stop the server with Ctrl-C. It does not remove its files on Ctrl-C, so delete them yourself:

```sh
rm -f /tmp/sentinel-dev.sock /tmp/sentinel-dev.sock.token
```

The server will not restart until both are gone.

## What it logs

One line per request on stderr: `<UTC time> <toolName> <actionKind> <effect> <reason>`. When a rule needs approval, one more line: `<UTC time> approval <apr_id> <actionKind> <toolName> (stdin: ...)`. It never logs the raw resource (it can hold secrets) or the token. Tool names with control characters are replaced by `?`.

## Approving

A `git ...` call hits a `require_approval` rule in the example contract. The hook blocks while the server waits (120 s window; `--approval-window-secs <1-600>` changes it). Type one command per line on the server's stdin, using the id from the `approval` log line:

```
approve apr_...
deny apr_...
```

No decision in time, or `deny`, answers `deny` to the hook. Approving is single use for that one call; the same call again opens a new approval. The socket has no approve command, on purpose: the agent can reach it and holds the token. Set the hook's settings `timeout` to at least 150 s.

## Limits

- Simulated and labelled as such. Nothing it reports is verified protection.
- One thread per connection, so a waiting approval or a stalled client blocks only itself. The request line has a 10 s read timeout and replies a 5 s write timeout; there is no cap on connections (dev only).
- Malformed requests are answered `deny` without a log line.
- `require_approval` is never answered as such; the reply is allow or deny after the wait.
- Claude Code's own permission rules still apply. The hook only sees the tools it is registered for.

## Tests

```sh
cargo test -p sentinel-ipc --test dev_server
```

The tests start the example through `cargo run`, check the token and socket modes, check that the log holds no token or raw resource, and check that the example contract validates after substituting a root.
