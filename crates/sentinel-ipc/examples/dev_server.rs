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
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::os::unix::net::UnixListener;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    use sentinel_ipc::{Authorizer, serve_one, utc_now};
    use sentinel_types::{
        ContractStatus, EnforcementStatus, Platform, ProtectedSession, Provenance,
        SecurityContract, SessionState,
    };
    use serde::Serialize;

    const USAGE: &str = "usage: dev_server --contract <contract.json> --socket <path> [--token-file <path>] [--approval-window-secs <1-600>]";
    /// Reading the request line only. The approval wait that follows is not bounded by it.
    const READ_TIMEOUT: Duration = Duration::from_secs(10);
    const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
    const SESSION_ID: &str = "ses_01J9Z3K8V0XQ7T5R2M4NSESDEV";

    struct Args {
        contract: PathBuf,
        socket: PathBuf,
        token_file: Option<PathBuf>,
        window_secs: Option<u32>,
    }

    pub fn run() -> Result<(), String> {
        let args = parse_args()?;
        let text =
            fs::read_to_string(&args.contract).map_err(|e| format!("cannot read contract: {e}"))?;
        let contract: SecurityContract = serde_json::from_str(&text)
            .map_err(|e| format!("not a valid SecurityContract: {e}"))?;
        if contract.status != ContractStatus::Active {
            return Err("contract status is not active; refusing to start".to_owned());
        }
        let session = ProtectedSession {
            id: SESSION_ID.to_owned(),
            agent_id: contract.agent_id.clone(),
            contract_id: contract.id.clone(),
            state: SessionState::Active,
            enforcement_level: EnforcementStatus::Advisory,
            platform: if cfg!(target_os = "macos") {
                Platform::Macos
            } else {
                Platform::Linux
            },
            workspace_root: std::env::current_dir()
                .map_err(|e| format!("cannot read working directory: {e}"))?
                .to_string_lossy()
                .into_owned(),
            started_at: Some(utc_now()),
            stopped_at: None,
            error: None,
            provenance: Provenance::Simulated,
        };

        let socket = args.socket;
        let token_path = args
            .token_file
            .unwrap_or_else(|| default_token_path(&socket));
        if fs::symlink_metadata(&socket).is_ok() {
            return Err("socket path already exists; delete it first".to_owned());
        }
        let token = random_token()?;
        // create_new fails if the file exists, so a live token is never overwritten.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&token_path)
            .map_err(|e| format!("cannot create token file (it must not exist): {e}"))?;
        let _token_file = Cleanup(token_path.clone());
        file.write_all(token.as_bytes())
            .map_err(|e| format!("cannot write token file: {e}"))?;

        let listener =
            UnixListener::bind(&socket).map_err(|e| format!("cannot bind socket: {e}"))?;
        let _socket_file = Cleanup(socket.clone());
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("cannot set socket mode: {e}"))?;

        // The workspace is the directory the server was started in, the same as `workspace_root`.
        let workspace = sentinel_sandbox::Workspace::new(Path::new(&session.workspace_root))
            .map_err(|e| format!("cannot open workspace: {e:?}"))?;
        let mut authorizer = Authorizer::new(session, contract, token, workspace)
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

        for stream in listener.incoming() {
            let stream = match stream {
                Ok(stream) => stream,
                Err(e) => {
                    eprintln!("dev_server: accept failed: {e}");
                    continue;
                }
            };
            // A stream without timeouts is dropped, so the hook times out and denies.
            if stream.set_read_timeout(Some(READ_TIMEOUT)).is_err()
                || stream.set_write_timeout(Some(WRITE_TIMEOUT)).is_err()
            {
                continue;
            }
            // One thread per connection, so a stalled client or a waiting approval blocks only itself.
            let authorizer = Arc::clone(&authorizer);
            std::thread::spawn(move || {
                serve_one(stream, |req| {
                    let resp = authorizer.authorize(req);
                    eprintln!(
                        "{} {} {} {} {}",
                        utc_now(),
                        printable(&req.tool_name),
                        wire_name(&req.action_kind),
                        wire_name(&resp.effect),
                        resp.reason
                    );
                    resp
                });
            });
        }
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

    /// 32 random bytes from the kernel, hex-encoded.
    fn random_token() -> Result<String, String> {
        use std::io::Read;
        let mut bytes = [0u8; 32];
        fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|e| format!("cannot read /dev/urandom: {e}"))?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    /// Removes a file this run created when `run` returns early. Ctrl-C skips it; see the README.
    struct Cleanup(PathBuf);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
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
