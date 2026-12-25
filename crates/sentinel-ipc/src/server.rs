//! Unix-socket hook server shared by the dev server example and the desktop shell.
//!
//! Creates a 0600 token file and a 0600 socket (leftovers of a dead instance are replaced, anything else
//! is refused) and serves one request per connection on its own thread. The socket has no command that resolves approvals:
//! the agent can reach it and holds the token. Nothing here prints the token or a raw resource.

use std::cell::Cell;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use sentinel_types::{ContractStatus, PolicyRuleInput, SecurityContract, ValidateContractRequest};

use crate::{Authorizer, HookRequest, HookResponse, serve_one};

/// Total time for reading the request line. The approval wait that follows is not bounded by it.
const READ_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Connections whose request line is still being read. Ones waiting for an approval do not count.
const MAX_READING: usize = 64;
/// Pause after a failed accept, so a persistent error (no free descriptors) does not spin.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);
/// Invalid fields named in the startup error; the rest are only counted.
const LISTED_ERRORS: usize = 10;
const ALREADY_RUNNING: &str =
    "SENTINEL is already running. Close the other copy, then start SENTINEL again.";

unsafe extern "C" {
    safe fn geteuid() -> u32;
}

/// The authorizer a server answers with, so the app can replace it while the socket stays.
pub type Slot = Arc<RwLock<Option<Arc<Authorizer>>>>;

/// Reads a SecurityContract JSON file. It must be `active` and pass `validate_contract`.
/// The errors are shown to the user and never quote the file.
pub fn load_active_contract(path: &Path) -> Result<SecurityContract, String> {
    let text = fs::read_to_string(path).map_err(|e| {
        format!("Cannot read the contract file ({e}). Check that the path names a readable file, then restart SENTINEL.")
    })?;
    // serde's own message can quote the file, so only the position is reported.
    let contract: SecurityContract = serde_json::from_str(&text).map_err(|e| {
        format!(
            "The contract file is not a valid SecurityContract (line {}, column {}). Fix the file, then restart SENTINEL.",
            e.line(),
            e.column()
        )
    })?;
    if contract.status != ContractStatus::Active {
        return Err(
            "The contract is not active. Choose an active contract file, then restart SENTINEL."
                .to_owned(),
        );
    }
    let checked = sentinel_contracts::validate_contract(&ValidateContractRequest {
        agent_id: contract.agent_id.clone(),
        name: contract.name.clone(),
        rules: contract
            .rules
            .iter()
            .map(|r| PolicyRuleInput {
                effect: r.effect,
                action_kind: r.action_kind,
                resource: r.resource.clone(),
                description: r.description.clone(),
                enabled: r.enabled,
            })
            .collect(),
    });
    if !checked.valid {
        let mut listed: Vec<String> = checked
            .errors
            .iter()
            .take(LISTED_ERRORS)
            .map(|e| format!("{}: {}", e.path, e.message))
            .collect();
        if checked.errors.len() > LISTED_ERRORS {
            listed.push(format!("and {} more", checked.errors.len() - LISTED_ERRORS));
        }
        return Err(format!(
            "The contract is not valid. Fix these fields, then restart SENTINEL. {}.",
            listed.join("; ")
        ));
    }
    Ok(contract)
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
    read_timeout: Duration,
    max_reading: usize,
    /// Last, so it is released after the files above are removed.
    lock: File,
}

/// Takes `<socket>.lock` for as long as the returned file is open. The kernel releases it when the process
/// dies, so only the holder may remove leftovers, and two instances starting at once cannot remove each
/// other's files. The lock file itself is never removed: that would let a second instance lock a new one.
fn lock_instance(socket: &Path) -> Result<File, String> {
    let mut path = socket.as_os_str().to_owned();
    path.push(".lock");
    let cannot = |e: io::Error| format!("Cannot lock SENTINEL's runtime folder ({e}).");
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map_err(cannot)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(ALREADY_RUNNING.to_owned()),
        Err(TryLockError::Error(e)) => Err(cannot(e)),
    }
}

/// Removes what a crashed instance left: a socket of ours that refuses connections, and our token file.
/// Anything else is refused and left in place. Nothing is removed unless both paths pass.
fn clear_leftovers(socket: &Path, token_path: &Path) -> Result<(), String> {
    let uid = geteuid();
    let foreign = |path: &Path| {
        format!(
            "Something SENTINEL did not create is at {}. Remove it, then restart SENTINEL.",
            path.display()
        )
    };
    let look = |path: &Path| match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(foreign(path)),
    };
    let old_socket = match look(socket)? {
        None => false,
        Some(meta) if meta.file_type().is_socket() && meta.uid() == uid => {
            match UnixStream::connect(socket) {
                Ok(_) => return Err(ALREADY_RUNNING.to_owned()),
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => true,
                Err(_) => return Err(foreign(socket)),
            }
        }
        Some(_) => return Err(foreign(socket)),
    };
    // A token is 64 characters: a longer file is someone's data at a mistyped path.
    let old_token = match look(token_path)? {
        None => false,
        Some(meta) if meta.is_file() && meta.uid() == uid && meta.len() <= 64 => true,
        Some(_) => return Err(foreign(token_path)),
    };
    for path in [
        old_socket.then_some(socket),
        old_token.then_some(token_path),
    ]
    .into_iter()
    .flatten()
    {
        fs::remove_file(path).map_err(|e| {
            format!(
                "Cannot remove the leftover file {} ({e}). Remove it, then restart SENTINEL.",
                path.display()
            )
        })?;
    }
    Ok(())
}

/// Creates the token file (mode 0600) and binds the socket (mode 0600). Leftovers of a dead instance are
/// removed first; a running instance or any other file at either path is refused.
/// Both files are removed again if this fails or the returned value is dropped.
pub fn bind(socket: &Path, token_path: &Path) -> Result<Bound, String> {
    let lock = lock_instance(socket)?;
    clear_leftovers(socket, token_path)?;
    let token = random_token()?;
    // create_new fails if the file exists, so a live token is never overwritten.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(token_path)
        .map_err(|e| format!("Cannot create the token file ({e})."))?;
    let token_file = Cleanup(token_path.to_owned());
    file.write_all(token.as_bytes())
        .map_err(|e| format!("Cannot write the token file ({e})."))?;

    let listener =
        UnixListener::bind(socket).map_err(|e| format!("Cannot open the hook socket ({e})."))?;
    let socket_file = Cleanup(socket.to_owned());
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("Cannot restrict the hook socket ({e})."))?;
    Ok(Bound {
        token,
        listener,
        token_file,
        socket_file,
        read_timeout: READ_TIMEOUT,
        max_reading: MAX_READING,
        lock,
    })
}

/// A running accept loop. Dropping it removes the token file and socket; the thread stops with the process.
pub struct ServerHandle {
    thread: JoinHandle<()>,
    _token_file: Cleanup,
    _socket_file: Cleanup,
    _lock: File,
}

impl ServerHandle {
    /// Blocks while the accept loop runs, which is until the process ends.
    pub fn join(self) {
        let _ = self.thread.join();
    }
}

/// A socket whose reads must all finish by `deadline`: a per-read timeout alone lets a slow sender stay.
struct DeadlineStream {
    stream: UnixStream,
    deadline: Instant,
}

impl Read for DeadlineStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // Fails on macOS once the peer has closed; then the read cannot block anyway.
        let _ = self.stream.set_read_timeout(Some(left));
        self.stream.read(buf)
    }
}

impl Write for DeadlineStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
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
        self.serve_slot(Arc::new(RwLock::new(Some(authorizer))), on_decision)
    }

    /// Like `serve`, asking whatever authorizer the slot holds when a request arrives. Empty denies.
    pub fn serve_slot(
        self,
        slot: Slot,
        on_decision: impl Fn(&HookRequest, &HookResponse) + Send + Sync + 'static,
    ) -> ServerHandle {
        let on_decision = Arc::new(on_decision);
        let listener = self.listener;
        let (read_timeout, max_reading) = (self.read_timeout, self.max_reading);
        let thread = std::thread::spawn(move || {
            // One clone per connection still being read.
            let reading = Arc::new(());
            for stream in listener.incoming() {
                let stream = match stream {
                    Ok(stream) => stream,
                    Err(e) => {
                        eprintln!("sentinel-ipc: accept failed: {e}");
                        std::thread::sleep(ACCEPT_BACKOFF);
                        continue;
                    }
                };
                // Dropping a stream makes the hook deny.
                if Arc::strong_count(&reading) > max_reading
                    || stream.set_read_timeout(Some(read_timeout)).is_err()
                    || stream.set_write_timeout(Some(WRITE_TIMEOUT)).is_err()
                {
                    continue;
                }
                let stream = DeadlineStream {
                    stream,
                    deadline: Instant::now() + read_timeout,
                };
                let held = Cell::new(Some(Arc::clone(&reading)));
                // One thread per connection, so a stalled client or a waiting approval blocks only itself.
                let current = Arc::clone(&slot);
                let on_decision = Arc::clone(&on_decision);
                let spawned = std::thread::Builder::new().spawn(move || {
                    serve_one(stream, |req| {
                        // Read done: free the slot before any approval wait.
                        drop(held.take());
                        let authorizer = current.read().ok().and_then(|s| s.clone());
                        let resp = match authorizer {
                            Some(authorizer) => authorizer.authorize(req),
                            None => HookResponse::deny("state unavailable"),
                        };
                        on_decision(req, &resp);
                        resp
                    });
                });
                if let Err(e) = spawned {
                    eprintln!("sentinel-ipc: connection dropped, no thread: {e}");
                }
            }
        });
        ServerHandle {
            thread,
            _token_file: self.token_file,
            _socket_file: self.socket_file,
            _lock: self.lock,
        }
    }
}

/// 32 random bytes from the kernel, hex-encoded.
pub fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| format!("cannot read /dev/urandom: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};

    use super::*;
    use crate::simulated_session;

    const DEADLINE: Duration = Duration::from_secs(3);

    /// A server over a fresh directory that allows `ls` and gates `git`.
    fn server(name: &str, max_reading: usize) -> (PathBuf, String, Arc<Authorizer>, ServerHandle) {
        let dir = std::env::temp_dir().join(format!("sipc-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let rule = |id: &str, effect: &str, resource: &str| {
            serde_json::json!({ "id": id, "contractId": "ctr_1", "effect": effect,
                "actionKind": "shell_exec", "resource": resource, "enabled": true })
        };
        let contract: SecurityContract = serde_json::from_value(serde_json::json!({
            "id": "ctr_1", "agentId": "agt_1", "name": "t", "status": "active", "defaultEffect": "deny",
            "rules": [rule("rul_1", "allow", "ls"), rule("rul_2", "require_approval", "git")],
            "provenance": "simulated",
            "createdAt": "2026-12-20T00:00:00Z", "updatedAt": "2026-12-20T00:00:00Z"
        }))
        .unwrap();
        let mut bound = bind(&dir.join("s"), &dir.join("t")).unwrap();
        bound.read_timeout = DEADLINE;
        bound.max_reading = max_reading;
        let token = bound.token.clone();
        let session = simulated_session(&contract, dir.to_str().unwrap());
        let workspace = sentinel_sandbox::Workspace::new(&dir).unwrap();
        let authorizer = Arc::new(
            Authorizer::new(session, contract, token.clone(), workspace).with_approval_window(60),
        );
        let handle = bound.serve(Arc::clone(&authorizer), |_, _| {});
        (dir, token, authorizer, handle)
    }

    fn connect(dir: &Path) -> UnixStream {
        let stream = UnixStream::connect(dir.join("s")).unwrap();
        // Fails on macOS once the server has closed; then the read cannot block anyway.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        stream
    }

    fn send(dir: &Path, token: &str, resource: &str) -> UnixStream {
        let mut stream = connect(dir);
        let req = serde_json::json!({ "version": 1, "sessionToken": token, "toolName": "Bash",
            "actionKind": "shell_exec", "rawResource": resource, "cwd": dir, "toolUseId": "tu" });
        // Over the cap the server may close first; the reply is then empty, which each test checks.
        let _ = stream.write_all(format!("{req}\n").as_bytes());
        stream
    }

    /// The reply line, or empty when the server closed without one.
    fn reply(stream: UnixStream) -> String {
        let mut line = String::new();
        let _ = BufReader::new(stream).read_line(&mut line);
        line
    }

    fn eventually(mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(Instant::now() < deadline, "it never happened");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_trickling_client_is_cut_off_at_the_total_deadline() {
        let (dir, token, _authorizer, _handle) = server("slow", 64);
        let slow = connect(&dir);
        let mut writer = slow.try_clone().unwrap();
        // Each gap is far below the deadline, so only a total deadline ends this.
        let trickle = std::thread::spawn(move || {
            for _ in 0..400 {
                if writer.write_all(b"x").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let started = Instant::now();
        assert!(reply(slow).contains("malformed request"));
        assert!(started.elapsed() < Duration::from_secs(10));
        // Positive control: a normal request is answered.
        assert!(reply(send(&dir, &token, "ls")).contains("\"allow\""));
        trickle.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unread_connections_are_capped_and_waiting_approvals_are_not_counted() {
        let (dir, token, authorizer, _handle) = server("cap", 2);
        // Two approval waits, one after the other, then an allow: none of them holds a slot.
        let waiting: Vec<_> = (0..2)
            .map(|n| {
                let stream = send(&dir, &token, "git status");
                eventually(|| authorizer.pending_approvals().len() == n + 1);
                stream
            })
            .collect();
        assert!(reply(send(&dir, &token, "ls")).contains("\"allow\""));
        let idle = [connect(&dir), connect(&dir)];
        let started = Instant::now();
        assert_eq!(reply(send(&dir, &token, "ls")), "", "over the cap");
        assert!(started.elapsed() < DEADLINE);
        // The deadline frees the slots.
        for stream in idle {
            assert!(reply(stream).contains("malformed request"));
        }
        // A slot is freed just after its reply is sent.
        eventually(|| reply(send(&dir, &token, "ls")).contains("\"allow\""));
        assert_eq!(authorizer.pending_approvals().len(), 2, "still waiting");
        drop(waiting);
        let _ = fs::remove_dir_all(&dir);
    }
}
