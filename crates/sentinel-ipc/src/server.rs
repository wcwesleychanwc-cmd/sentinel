//! Unix-socket hook server shared by the dev server example and the desktop shell.
//!
//! Creates a 0600 token file and a 0600 socket (it refuses if either exists) and serves one
//! request per connection on its own thread. The socket has no command that resolves approvals:
//! the agent can reach it and holds the token. Nothing here prints the token or a raw resource.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sentinel_types::{
    ContractStatus, EnforcementStatus, Platform, ProtectedSession, Provenance, SecurityContract,
    SessionState,
};

use crate::{Authorizer, HookRequest, HookResponse, serve_one, utc_now};

/// Reading the request line only. The approval wait that follows is not bounded by it.
const READ_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const SESSION_ID: &str = "ses_01J9Z3K8V0XQ7T5R2M4NSESDEV";

/// Reads a SecurityContract JSON file. Anything but an `active` contract is refused.
pub fn load_active_contract(path: &Path) -> Result<SecurityContract, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("cannot read contract: {e}"))?;
    let contract: SecurityContract =
        serde_json::from_str(&text).map_err(|e| format!("not a valid SecurityContract: {e}"))?;
    if contract.status != ContractStatus::Active {
        return Err("contract status is not active; refusing to start".to_owned());
    }
    Ok(contract)
}

/// A fixed Active session for hosts without a session lifecycle. Always `simulated`, never protection.
pub fn simulated_session(contract: &SecurityContract, workspace_root: &str) -> ProtectedSession {
    ProtectedSession {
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
        workspace_root: workspace_root.to_owned(),
        started_at: Some(utc_now()),
        stopped_at: None,
        error: None,
        provenance: Provenance::Simulated,
    }
}

/// Removes a file this run created when dropped. A killed process skips it.
struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A created token file and a bound socket, not yet serving. The token is needed to build the Authorizer.
pub struct Bound {
    /// Secret. Written to the token file only; never print or log it.
    pub token: String,
    listener: UnixListener,
    token_file: Cleanup,
    socket_file: Cleanup,
}

/// Creates the token file (mode 0600, must not exist) and binds the socket (mode 0600, must not exist).
/// Both files are removed again if this fails or the returned value is dropped.
pub fn bind(socket: &Path, token_path: &Path) -> Result<Bound, String> {
    if fs::symlink_metadata(socket).is_ok() {
        return Err("socket path already exists; delete it first".to_owned());
    }
    let token = random_token()?;
    // create_new fails if the file exists, so a live token is never overwritten.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(token_path)
        .map_err(|e| format!("cannot create token file (it must not exist): {e}"))?;
    let token_file = Cleanup(token_path.to_owned());
    file.write_all(token.as_bytes())
        .map_err(|e| format!("cannot write token file: {e}"))?;

    let listener = UnixListener::bind(socket).map_err(|e| format!("cannot bind socket: {e}"))?;
    let socket_file = Cleanup(socket.to_owned());
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("cannot set socket mode: {e}"))?;
    Ok(Bound {
        token,
        listener,
        token_file,
        socket_file,
    })
}

/// A running accept loop. Dropping it removes the token file and socket; the thread stops with the process.
pub struct ServerHandle {
    thread: JoinHandle<()>,
    _token_file: Cleanup,
    _socket_file: Cleanup,
}

impl ServerHandle {
    /// Blocks while the accept loop runs, which is until the process ends.
    pub fn join(self) {
        let _ = self.thread.join();
    }
}

impl Bound {
    /// Starts the accept loop on a background thread. `on_decision` sees every answered request and
    /// must not log the raw resource.
    pub fn serve(
        self,
        authorizer: Arc<Authorizer>,
        on_decision: impl Fn(&HookRequest, &HookResponse) + Send + Sync + 'static,
    ) -> ServerHandle {
        let on_decision = Arc::new(on_decision);
        let listener = self.listener;
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming() {
                let stream = match stream {
                    Ok(stream) => stream,
                    Err(e) => {
                        eprintln!("sentinel-ipc: accept failed: {e}");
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
                let on_decision = Arc::clone(&on_decision);
                std::thread::spawn(move || {
                    serve_one(stream, |req| {
                        let resp = authorizer.authorize(req);
                        on_decision(req, &resp);
                        resp
                    });
                });
            }
        });
        ServerHandle {
            thread,
            _token_file: self.token_file,
            _socket_file: self.socket_file,
        }
    }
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
