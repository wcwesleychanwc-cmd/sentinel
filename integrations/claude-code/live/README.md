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

One line per request on stderr: `<UTC time> <toolName> <actionKind> <effect> <reason>`. It never logs the raw resource (it can hold secrets) or the token. Tool names with control characters are replaced by `?`.

## Limits

- Simulated and labelled as such. Nothing it reports is verified protection.
- Handles one connection at a time. Each stream has a 5 s read and write timeout, but a client that keeps trickling bytes can still hold the server past 5 s.
- Malformed requests are answered `deny` without a log line.
- `require_approval` is answered as such. The hook treats it as deny until `P3-D1-03`.
- Claude Code's own permission rules still apply. The hook only sees the tools it is registered for.

## Tests

```sh
cargo test -p sentinel-ipc --test dev_server
```

The tests start the example through `cargo run`, check the token and socket modes, check that the log holds no token or raw resource, and check that the example contract validates after substituting a root.
