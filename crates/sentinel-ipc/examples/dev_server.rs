//! Development-only backend for the live hook tests (P3-D1-01). Never shipped.
//!
//! Serves one Unix socket with a simulated Active session built from a SecurityContract JSON.
//! Every decision comes from `Authorizer`; this file only wires it to a socket and logs one line
//! per request. The log holds neither the raw resource nor the token.
//! A `require_approval` request waits for `approve <id>` or `deny <id>` on stdin (one per line).
//! The socket cannot decide approvals: the agent can reach it and holds the token.
//!
//! cargo run -p sentinel-ipc --example dev_server -- --contract <contract.json> --socket <path> [--token-file <path>] [--approval-window-secs <1-600>]

#[cfg(unix)]
mod imp {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use sentinel_ipc::server::{bind, load_active_contract};
    use sentinel_ipc::simulated_session;
    use sentinel_ipc::{Authorizer, utc_now};
    use serde::Serialize;

    const USAGE: &str = "usage: dev_server --contract <contract.json> --socket <path> [--token-file <path>] [--approval-window-secs <1-600>]";

    struct Args {
        contract: PathBuf,
        socket: PathBuf,
        token_file: Option<PathBuf>,
        window_secs: Option<u32>,
    }

    pub fn run() -> Result<(), String> {
        let args = parse_args()?;
        let contract = load_active_contract(&args.contract)?;
        // The workspace is the directory the server was started in.
        let workspace_root = std::env::current_dir()
            .map_err(|e| format!("cannot read working directory: {e}"))?
            .to_string_lossy()
            .into_owned();
        let session = simulated_session(&contract, &workspace_root);

        let socket = args.socket;
        let token_path = args
            .token_file
            .unwrap_or_else(|| default_token_path(&socket));
        let bound = bind(&socket, &token_path)?;

        let workspace = sentinel_sandbox::Workspace::new(Path::new(&workspace_root))
            .map_err(|e| format!("cannot open workspace: {e:?}"))?;
        let mut authorizer = Authorizer::new(session, contract, bound.token.clone(), workspace)
            .with_approval_observer(|id, kind, tool| {
                // Not the resource or summary: both can hold the raw secret path or command.
                eprintln!(
                    "{} approval {id} {} {} (stdin: approve {id} | deny {id})",
                    utc_now(),
                    wire_name(&kind),
                    printable(tool)
                );
            });
        if let Some(secs) = args.window_secs {
            authorizer = authorizer.with_approval_window(secs);
        }
        let authorizer = Arc::new(authorizer);
        {
            let authorizer = Arc::clone(&authorizer);
            std::thread::spawn(move || stdin_commands(&authorizer));
        }
        eprintln!(
            "dev_server: listening on {} (token file {}); simulated, not protection",
            socket.display(),
            token_path.display()
        );

        bound
            .serve(authorizer, |req, resp| {
                eprintln!(
                    "{} {} {} {} {}",
                    utc_now(),
                    printable(&req.tool_name),
                    wire_name(&req.action_kind),
                    wire_name(&resp.effect),
                    resp.reason
                );
            })
            .join();
        Ok(())
    }

    /// `approve <id>` or `deny <id>`, one per line. Anything else prints usage and changes nothing.
    fn stdin_commands(authorizer: &Authorizer) {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { return };
            let parts: Vec<&str> = line.split_whitespace().collect();
            let result = match parts.as_slice() {
                ["approve", id] => authorizer.resolve_approval(id, true),
                ["deny", id] => authorizer.resolve_approval(id, false),
                _ => {
                    eprintln!("dev_server: usage: approve <id> | deny <id>");
                    continue;
                }
            };
            if let Err(e) = result {
                eprintln!("dev_server: cannot resolve approval: {e:?}");
            }
        }
    }

    fn parse_args() -> Result<Args, String> {
        let (mut contract, mut socket, mut token_file, mut window_secs) = (None, None, None, None);
        let mut it = std::env::args_os().skip(1);
        while let Some(flag) = it.next() {
            let value = PathBuf::from(it.next().ok_or_else(|| USAGE.to_owned())?);
            match flag.to_str() {
                Some("--contract") => contract = Some(value),
                Some("--socket") => socket = Some(value),
                Some("--token-file") => token_file = Some(value),
                Some("--approval-window-secs") => {
                    window_secs = Some(
                        value
                            .to_str()
                            .and_then(|v| v.parse::<u32>().ok())
                            .filter(|v| (1..=600).contains(v))
                            .ok_or_else(|| USAGE.to_owned())?,
                    );
                }
                _ => return Err(USAGE.to_owned()),
            }
        }
        Ok(Args {
            contract: contract.ok_or_else(|| USAGE.to_owned())?,
            socket: socket.ok_or_else(|| USAGE.to_owned())?,
            token_file,
            window_secs,
        })
    }

    fn default_token_path(socket: &Path) -> PathBuf {
        let mut name = socket.as_os_str().to_owned();
        name.push(".token");
        PathBuf::from(name)
    }

    /// Tool names come from the client, so control characters are replaced to keep one line per request.
    fn printable(s: &str) -> String {
        s.chars()
            .take(128)
            .map(|c| if c.is_control() { '?' } else { c })
            .collect()
    }

    fn wire_name<T: Serialize>(value: &T) -> String {
        match serde_json::to_value(value) {
            Ok(serde_json::Value::String(s)) => s,
            _ => "unknown".to_owned(),
        }
    }
}

#[cfg(unix)]
fn main() {
    if let Err(message) = imp::run() {
        eprintln!("dev_server: {message}");
        std::process::exit(1);
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("unsupported");
    std::process::exit(1);
}
