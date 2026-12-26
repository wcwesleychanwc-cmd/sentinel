//! Unix only: choosing a folder, launching the agent and watching its launcher.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sentinel_audit::events::{contract_activated_event, new_id, session_event, warning_event};
use sentinel_ipc::server::{bind, random_token};
use sentinel_ipc::{Authorizer, DEFAULT_APPROVAL_WINDOW_SECS, utc_now};
use sentinel_sandbox::{Isolation, IsolationError, Workspace, end_processes};
use sentinel_types::{
    ContractStatus, DefaultEffect, EnforcementStatus, ErrorCode, ErrorEnvelope, EventCategory,
    ProtectedSession, Provenance, SecurityContract, SessionState, SetWorkspaceRequest, Severity,
    StartSessionRequest, WorkspaceStatus,
};
use serde_json::{Value, json};

use super::{Allow, Inner, Isolate, Running, SESSION_LIMIT, Sessions, placeholder};
use crate::launcher::{LAUNCH_FILE, Launch};
use crate::state::{attributed, internal, loaded_agent, parse};
use crate::{AppState, AuditStore, build_authorizer, envelope};

const SIGKILL: i32 = 9;
/// The tools Claude Code asks about by itself. A tool missing here is asked about twice, never allowed.
const OWN_PROMPTS_OFF: [&str; 7] = [
    "Bash",
    "Edit",
    "NotebookEdit",
    "Read",
    "WebFetch",
    "WebSearch",
    "Write",
];
/// The hook's own settings timeout, above the approval window (integrations/claude-code/README.md).
const HOOK_TIMEOUT_SECS: u32 = 150;
/// After a stop, longer than the launcher's own grace: then the app ends the agent itself.
const FORCE_AFTER: Duration = Duration::from_secs(6);
/// The same at app exit, where the user is waiting.
const EXIT_WAIT: Duration = Duration::from_secs(4);

unsafe extern "C" {
    safe fn kill(pid: i32, signal: i32) -> i32;
}

/// What exists only while a launcher may be connected.
pub(super) struct Live {
    authorizer: Arc<Authorizer>,
    audit: Arc<AuditStore>,
    folder: PathBuf,
    /// The agent's temporary folder, resolved. Its limits are recognised by it.
    temp: PathBuf,
    socket: PathBuf,
    /// The launcher, once it said it is ready.
    control: Option<UnixStream>,
    /// The agent's process id, until the launcher reports it gone.
    child: Option<i32>,
    /// Stops listening when dropped.
    _proxy: Box<dyn Send>,
}

enum End {
    Stopped,
    Failed(ErrorEnvelope),
}

fn unavailable(message: &str) -> ErrorEnvelope {
    envelope(ErrorCode::EnforcementUnavailable, message)
}

/// Ends the running session: state, authorizer, proxy, files, record.
fn finish(sessions: &Sessions, inner: &mut Inner, end: End) -> Option<ProtectedSession> {
    let Running { id, live } = inner.running.take()?;
    // The launcher went without saying the agent ended: it may be running on.
    if let Some(pid) = live.child {
        kill(pid, SIGKILL);
    }
    // Programs it left behind keep the old limits, so they go with the session.
    let end = if end_processes(&live.temp) {
        end
    } else {
        End::Failed(unavailable(
            "Some programs Claude started could not be ended. Log out or restart to end them.",
        ))
    };
    let now = utc_now();
    let state = inner.registry.get(&id)?.state;
    let end = match end {
        End::Stopped if state == SessionState::Starting => End::Failed(envelope(
            ErrorCode::SessionStateInvalid,
            "The session was stopped before Claude started.",
        )),
        other => other,
    };
    match end {
        End::Stopped => {
            if state == SessionState::Active {
                let stopping = inner
                    .registry
                    .transition(&id, SessionState::Stopping, &now)
                    .ok()?
                    .clone();
                let _ = live.authorizer.update_session(stopping.clone());
                sessions.changed(&stopping);
            }
            inner
                .registry
                .transition(&id, SessionState::Stopped, &now)
                .ok()?;
        }
        // Refused only if it has failed already, which is what is wanted.
        End::Failed(error) => {
            let _ = inner.registry.fail(&id, error, &now);
        }
    }
    let session = inner.registry.get(&id)?.clone();
    // Cancels what was waiting, then leaves nobody who can ask.
    let _ = live.authorizer.update_session(session.clone());
    if let Some(contract) = live.authorizer.contract() {
        let next = placeholder(&contract, &session.workspace_root);
        let _ = live.authorizer.bind_session(next, String::new());
    }
    if let Some(control) = &live.control {
        let _ = control.shutdown(Shutdown::Both);
    }
    let _ = fs::remove_file(&live.socket);
    let _ = fs::remove_dir_all(&live.folder);
    record(&live.audit, &session, &now);
    sessions.changed(&session);
    Some(session)
}

fn record(audit: &AuditStore, session: &ProtectedSession, now: &str) {
    let (message, severity) = match session.state {
        SessionState::Failed => ("Session failed.", Severity::Warning),
        _ => ("Session stopped.", Severity::Info),
    };
    let _ = audit.record(&session_event(session, message, severity, now));
}

/// `finish` for the threads that act on session `id` later: nothing happens if it is no longer running.
fn finish_if(sessions: &Sessions, id: &str, end: End) {
    let mut inner = sessions.lock();
    if inner.running.as_ref().is_some_and(|r| r.id == id) {
        finish(sessions, &mut inner, end);
    }
}

/// App exit: the launcher gets its time to end Claude gently, then the app ends what is left.
pub(super) fn abandon(sessions: &Arc<Sessions>) {
    sessions.stop_running();
    let deadline = Instant::now() + EXIT_WAIT;
    while sessions.is_running() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    finish(sessions, &mut sessions.lock(), End::Stopped);
}

pub(super) fn stop(sessions: &Arc<Sessions>, id: &str) -> Result<ProtectedSession, ErrorEnvelope> {
    let invalid = || {
        envelope(
            ErrorCode::SessionStateInvalid,
            "This session cannot be stopped.",
        )
    };
    let mut inner = sessions.lock();
    if !inner.running.as_ref().is_some_and(|r| r.id == id) {
        let known =
            inner.registry.get(id).is_some() || inner.retired.as_ref().is_some_and(|s| s.id == id);
        return Err(if known {
            invalid()
        } else {
            envelope(ErrorCode::NotFound, "Session not found.")
        });
    }
    match inner.registry.get(id).map(|s| s.state) {
        Some(SessionState::Starting) => {
            finish(sessions, &mut inner, End::Stopped).ok_or_else(internal)
        }
        Some(SessionState::Active) => {
            let session = inner
                .registry
                .transition(id, SessionState::Stopping, &utc_now())
                .map_err(|_| internal())?
                .clone();
            if let Some(run) = &inner.running {
                // Denies from here on, before the launcher has even heard.
                let _ = run.live.authorizer.update_session(session.clone());
                if let Some(control) = &run.live.control {
                    let _ = control.shutdown(Shutdown::Write);
                }
            }
            sessions.changed(&session);
            let (sessions, id) = (Arc::clone(sessions), id.to_owned());
            std::thread::spawn(move || {
                std::thread::sleep(FORCE_AFTER);
                // A suspended or hung launcher cannot end the agent.
                finish_if(&sessions, &id, End::Stopped);
            });
            Ok(session)
        }
        _ => Err(invalid()),
    }
}

/// Waits for the launcher to say it is ready. `None` ends the session, or it had already ended.
fn accept(
    sessions: &Sessions,
    id: &str,
    listener: &UnixListener,
    wait: Duration,
) -> Option<UnixStream> {
    let deadline = Instant::now() + wait;
    let late = || {
        let error = unavailable("Claude did not start in time.");
        finish_if(sessions, id, End::Failed(error));
        None
    };
    let stream = loop {
        if !sessions.lock().running.as_ref().is_some_and(|r| r.id == id) {
            return None;
        }
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return late(),
        }
    };
    let left = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    let mut line = [0; 6];
    if stream.set_nonblocking(false).is_err()
        || stream.set_read_timeout(Some(left)).is_err()
        || (&stream).read_exact(&mut line).is_err()
        || &line != b"ready\n"
        || stream.set_read_timeout(None).is_err()
    {
        return late();
    }
    Some(stream)
}

/// Makes the session active and tells the launcher to go. Everything must hold, or nothing starts.
fn activate(sessions: &Sessions, id: &str, mut stream: &UnixStream) -> bool {
    let mut guard = sessions.lock();
    let inner = &mut *guard;
    let Some(run) = inner.running.as_mut().filter(|r| r.id == id) else {
        return false;
    };
    let now = utc_now();
    let activated = run
        .live
        .authorizer
        .contract()
        .ok_or_else(internal)
        .and_then(|contract| {
            inner
                .registry
                .activate(id, &contract, &now)
                .cloned()
                .map_err(|_| envelope(ErrorCode::ContractInvalid, "The contract is not active."))
        });
    let failure = match activated {
        Ok(session) => {
            let started = session_event(&session, "Session started.", Severity::Info, &now);
            run.live.control = stream.try_clone().ok();
            if run.live.audit.record(&started).is_err() {
                unavailable("The session could not be recorded in the audit log.")
            } else if run.live.control.is_none()
                || run.live.authorizer.update_session(session.clone()).is_err()
                || stream.write_all(b"go\n").is_err()
            {
                unavailable("Claude could not be started.")
            } else {
                sessions.changed(&session);
                return true;
            }
        }
        Err(error) => error,
    };
    finish(sessions, inner, End::Failed(failure));
    false
}

/// Follows one launcher from connect to disconnect.
fn watch(sessions: &Sessions, id: &str, listener: UnixListener, wait: Duration) {
    let Some(stream) = accept(sessions, id, &listener, wait) else {
        return;
    };
    drop(listener);
    if !activate(sessions, id, &stream) {
        return;
    }
    let mut lines = BufReader::new(stream).lines();
    let mut failed = false;
    while let Some(Ok(line)) = lines.next() {
        let mut inner = sessions.lock();
        let Some(run) = inner.running.as_mut().filter(|r| r.id == id) else {
            return;
        };
        match line.split_once(' ') {
            // 0 and negative ids mean whole process groups to `kill`.
            Some(("child", pid)) => run.live.child = pid.parse().ok().filter(|p| *p > 1),
            _ => {
                run.live.child = None;
                failed |= line == "failed";
            }
        }
    }
    let end = if failed {
        End::Failed(unavailable("Claude could not be started."))
    } else {
        End::Stopped
    };
    finish_if(sessions, id, end);
}

/// True if `folder` is `inner` or a folder above it. Compares files, not spellings: case, links and the
/// macOS data volume all give a folder several paths.
fn holds(folder: &Path, inner: &Path) -> bool {
    let file = |p: &Path| fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
    let Some(target) = file(folder) else {
        return true;
    };
    let real = inner.canonicalize().unwrap_or_else(|_| inner.to_owned());
    let data_volume =
        Path::new("/System/Volumes/Data").join(real.strip_prefix("/").unwrap_or(&real));
    real.ancestors()
        .chain(data_volume.ancestors())
        .any(|a| file(a) == Some(target))
}

/// Starts a program inside the limits and tries to end it the way a stop does.
fn limits_end(isolate: &Isolate, limits: &Isolation) -> Option<bool> {
    let argv = isolate(limits, Path::new("/bin/cat"), &[]).ok()?;
    let (first, rest) = argv.split_first()?;
    let mut child = Command::new(first)
        .args(rest)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // An echo means the limits are on: `cat` only starts after them.
    let (mut to, mut from) = (child.stdin.take()?, child.stdout.take()?);
    let running = to.write_all(b"x").is_ok() && from.read_exact(&mut [0]).is_ok();
    let ended = end_processes(limits.temp_dir);
    // One that was missed sees the end of its input and succeeds.
    drop(to);
    let status = child.wait().ok()?;
    Some(running && ended && !status.success())
}

/// Tries what the limits must stop, with a control for each: reading and writing outside, and a direct
/// connection. A macOS change that weakens the limits is caught here, before the agent starts.
pub(super) fn limits_hold(isolate: &Isolate, limits: &Isolation) -> bool {
    let run = |program: &str, args: &[&OsStr]| {
        let args: Vec<OsString> = args.iter().map(|a| (*a).to_owned()).collect();
        let argv = isolate(limits, Path::new(program), &args).ok()?;
        let (first, rest) = argv.split_first()?;
        let status = Command::new(first)
            .args(rest)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()?;
        Some(status.success())
    };
    let (inside, Some(outside)) = (
        limits.temp_dir.join("check"),
        limits.temp_dir.parent().map(|p| p.join("check")),
    ) else {
        return false;
    };
    let Ok(other) = TcpListener::bind(("127.0.0.1", 0)) else {
        return false;
    };
    let Ok(other_port) = other.local_addr().map(|a| a.port()) else {
        return false;
    };
    if fs::write(&inside, "x").is_err() || fs::write(&outside, "x").is_err() {
        return false;
    }
    let read = |p: &Path| run("/bin/cat", &[p.as_os_str()]);
    let write = |p: &Path| run("/bin/cp", &["/dev/null".as_ref(), p.as_os_str()]);
    let connect = |port: u16| {
        let port = port.to_string();
        run(
            "/usr/bin/nc",
            &["-z", "-w", "2", "127.0.0.1", &port].map(OsStr::new),
        )
    };
    let held = read(&inside) == Some(true)
        && write(&inside) == Some(true)
        && connect(limits.proxy_port) == Some(true)
        && read(&outside) == Some(false)
        && write(&outside) == Some(false)
        && connect(other_port) == Some(false)
        && limits_end(isolate, limits) == Some(true);
    let _ = fs::remove_file(&inside);
    let _ = fs::remove_file(&outside);
    held
}

/// One shell word, whatever it holds.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

impl AppState {
    /// Why the agent must not get `folder`.
    fn check_folder(&self, folder: &Path) -> Result<(), ErrorEnvelope> {
        let refuse = |why| Err(envelope(ErrorCode::InvalidArgument, why));
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let (Some(home), Some(app), Some(hook)) = (home, self.host.app(), self.host.hook()) else {
            return Err(internal());
        };
        if folder.parent().is_none() || holds(folder, &home) {
            return refuse(
                "Choose a project folder, not the whole disk, your home folder or a folder above it.",
            );
        }
        // Keys, sign-ins and settings live here (`~/.ssh`, `~/.claude`, `~/Library`).
        if let Ok(rest) = folder.strip_prefix(home.canonicalize().map_err(|_| internal())?)
            && let Some(first) = rest.components().next()
            && (first.as_os_str().as_encoded_bytes().starts_with(b".")
                || first.as_os_str().eq_ignore_ascii_case("Library"))
        {
            return refuse(
                "That folder holds settings or keys of your other programs. Choose a project folder.",
            );
        }
        for own in [self.audit()?.data_dir(), &self.host.runtime_dir()?] {
            if holds(folder, own) || holds(own, folder) {
                return refuse(
                    "That folder holds SENTINEL's own files, which the agent could change. Choose another folder.",
                );
            }
        }
        if holds(folder, &app) || holds(folder, &hook) {
            return refuse(
                "That folder holds SENTINEL's program, which the agent could change. Choose another folder.",
            );
        }
        Ok(())
    }

    /// Serves the hook for `workspaceRoot` under a new contract that allows nothing, with no session.
    pub fn set_workspace(&self, request: Value) -> Result<WorkspaceStatus, ErrorEnvelope> {
        let audit = self.audit()?;
        let req: SetWorkspaceRequest = parse(request)?;
        let _changes = self.changes.lock().map_err(|_| internal())?;
        if self.sessions.is_running() {
            return Err(envelope(ErrorCode::Conflict, "Stop the session first."));
        }
        let not_a_folder = || {
            envelope(
                ErrorCode::InvalidArgument,
                "Enter the full path of an existing folder.",
            )
        };
        let workspace = Workspace::new(&req.workspace_root).map_err(|_| not_a_folder())?;
        if !workspace.root().is_dir() {
            return Err(not_a_folder());
        }
        let root = workspace
            .root()
            .to_str()
            .ok_or_else(not_a_folder)?
            .to_owned();
        self.check_folder(workspace.root())?;

        let now = utc_now();
        // Each workspace gets a fresh agent binding. Drafts and manual edits
        // from an earlier folder cannot be accepted under this one.
        let agent_id = format!("agt_{}", &new_id("").to_uppercase()[2..]);
        let contract = SecurityContract {
            id: new_id("ctr_"),
            agent_id: agent_id.clone(),
            name: "Nothing allowed yet".to_owned(),
            status: ContractStatus::Active,
            default_effect: DefaultEffect::Deny,
            intent: None,
            proposal_source: None,
            rules: Vec::new(),
            approved_at: Some(now.clone()),
            provenance: Provenance::Real,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let session = placeholder(&contract, &root);
        let previous = self.current();
        let superseded = previous
            .as_ref()
            .and_then(|a| a.contract())
            .map_or_else(String::new, |c| c.id);
        let event =
            contract_activated_event(&session.id, &contract, &superseded, &now, Provenance::Real);

        let mut server = self.server.lock().map_err(|_| internal())?;
        if server.0.is_none() {
            let dir = self.host.runtime_dir()?;
            let socket = dir.join("hook.sock");
            let bound = bind(&socket, &dir.join("hook.token"))
                .map_err(|why| envelope(ErrorCode::Internal, &why))?;
            let handle = bound.serve_slot(Arc::clone(&self.slot), |_, _| {});
            *server = (Some(socket), Some(handle));
        }
        drop(server);
        let authorizer = build_authorizer(
            session.clone(),
            contract,
            // Nobody may ask until a session starts.
            String::new(),
            workspace,
            DEFAULT_APPROVAL_WINDOW_SECS,
            Arc::clone(audit),
        );
        // It only narrows, so a failed record does not stop it.
        let _ = audit.record(&attributed(&session, event));
        *self.slot.write().map_err(|_| internal())? = Some(authorizer);
        *self.agent.write().map_err(|_| internal())? =
            Some(loaded_agent(agent_id, Provenance::Real));
        self.from_env.store(false, Ordering::SeqCst);
        // Whoever still waits on the old folder is denied now.
        if let Some(old) = previous
            && let Some(mut session) = old.session()
        {
            self.sessions.retire(session.clone());
            if session.state == SessionState::Active {
                session.state = SessionState::Stopped;
                let _ = old.update_session(session);
            }
        }
        Ok(WorkspaceStatus {
            workspace_root: Some(root),
            provenance: Provenance::Real,
        })
    }

    /// Returns the session `starting`, or `failed` with the reason. The agent is never started without
    /// the operating system limits.
    pub fn start_session(&self, request: Value) -> Result<ProtectedSession, ErrorEnvelope> {
        let audit = Arc::clone(self.audit()?);
        let req: StartSessionRequest = parse(request)?;
        let _changes = self.changes.lock().map_err(|_| internal())?;
        let authorizer = self.authorizer()?;
        if !self
            .agent
            .read()
            .map_err(|_| internal())?
            .as_ref()
            .is_some_and(|a| a.id == req.agent_id)
        {
            return Err(envelope(ErrorCode::NotFound, "Agent not found."));
        }
        let contracts = authorizer.contracts().ok_or_else(internal)?;
        let invalid = |why| envelope(ErrorCode::ContractInvalid, why);
        let contract = match contracts.iter().position(|c| c.id == req.contract_id) {
            Some(0) => contracts[0].clone(),
            Some(_) => return Err(invalid("That contract has been replaced.")),
            None => return Err(envelope(ErrorCode::NotFound, "Contract not found.")),
        };
        if contract.status != ContractStatus::Active || contract.agent_id != req.agent_id {
            return Err(invalid("The contract is not active."));
        }
        if contract.provenance != Provenance::Real {
            return Err(invalid(
                "This contract is simulated. Choose the folder on the Sessions screen, then create a contract.",
            ));
        }
        let root = authorizer.workspace_root().ok_or_else(internal)?.to_owned();
        if !Path::new(&req.workspace_root)
            .canonicalize()
            .is_ok_and(|p| p == Path::new(&root))
        {
            return Err(envelope(
                ErrorCode::InvalidArgument,
                "That is not the folder the contract was made for.",
            ));
        }
        if self.sessions.is_running() {
            return Err(envelope(
                ErrorCode::Conflict,
                "A session is already running.",
            ));
        }
        if !self.host.supported {
            return Err(envelope(
                ErrorCode::UnsupportedPlatform,
                "Sessions are only supported on macOS so far.",
            ));
        }
        self.check_folder(Path::new(&root))?;
        let previous = authorizer.session().ok_or_else(internal)?;

        let session = placeholder(&contract, &root);
        let id = session.id.clone();
        let session = {
            let mut inner = self.sessions.lock();
            inner.registry.create(session).map_err(|_| internal())?;
            inner.order.push_back(id.clone());
            while inner.order.len() > SESSION_LIMIT {
                if let Some(oldest) = inner.order.pop_front() {
                    inner.registry.remove(&oldest);
                }
            }
            inner
                .registry
                .begin(&id, &contract, &utc_now())
                .map_err(|_| internal())?
                .clone()
        };

        self.sessions.changed(&session);
        match self.launch(&authorizer, &audit, &contract, &session) {
            Ok((listener, script)) => {
                self.sessions.retire(previous);
                let (sessions, watched, wait) =
                    (Arc::clone(&self.sessions), id.clone(), self.host.wait);
                std::thread::spawn(move || watch(&sessions, &watched, listener, wait));
                if (self.host.open)(&script).is_err() {
                    let error = unavailable("Terminal could not be opened.");
                    finish_if(&self.sessions, &id, End::Failed(error));
                    let inner = self.sessions.lock();
                    return inner.registry.get(&id).cloned().ok_or_else(internal);
                }
                let inner = self.sessions.lock();
                inner.registry.get(&id).cloned().ok_or_else(internal)
            }
            Err(error) => {
                let now = utc_now();
                let failed = self
                    .sessions
                    .lock()
                    .registry
                    .fail(&id, error, &now)
                    .map_err(|_| internal())?
                    .clone();
                record(&audit, &failed, &now);
                self.sessions.changed(&failed);
                Ok(failed)
            }
        }
    }

    /// Prepares the session folder, proxy and limits, and gives the authorizer the new session and token.
    /// On `Err` nothing is left behind and the authorizer is unchanged.
    fn launch(
        &self,
        authorizer: &Arc<Authorizer>,
        audit: &Arc<AuditStore>,
        contract: &SecurityContract,
        session: &ProtectedSession,
    ) -> Result<(UnixListener, PathBuf), ErrorEnvelope> {
        static SOCKETS: AtomicU32 = AtomicU32::new(0);
        let runtime = self.host.runtime_dir()?;
        let folder = runtime.join(&session.id);
        // Unique, so a late launcher of an earlier session cannot reach this one.
        let socket = runtime.join(format!(
            "c{}-{}.sock",
            std::process::id(),
            SOCKETS.fetch_add(1, Ordering::Relaxed)
        ));
        let built = self.prepare(authorizer, audit, contract, session, &folder, &socket);
        if built.is_err() {
            let _ = fs::remove_file(&socket);
            let _ = fs::remove_dir_all(&folder);
        }
        built
    }

    fn prepare(
        &self,
        authorizer: &Arc<Authorizer>,
        audit: &Arc<AuditStore>,
        contract: &SecurityContract,
        session: &ProtectedSession,
        folder: &Path,
        socket: &Path,
    ) -> Result<(UnixListener, PathBuf), ErrorEnvelope> {
        let io_error = |_: io::Error| unavailable("The session folder could not be prepared.");
        let not_utf8 = || unavailable("A path is not valid UTF-8.");
        let text = |p: &Path| p.to_str().map(str::to_owned).ok_or_else(not_utf8);
        let workspace = Workspace::new(&session.workspace_root)
            .map_err(|_| unavailable("The folder is no longer there."))?;
        let hook_socket = self
            .server
            .lock()
            .map_err(|_| internal())?
            .0
            .as_ref()
            .and_then(|s| s.canonicalize().ok())
            .ok_or_else(|| unavailable("The hook server is not running."))?;
        let app = self.host.app().ok_or_else(internal)?;
        let hook = self.host.hook().ok_or_else(internal)?;
        if !hook.is_file() {
            return Err(unavailable(
                "sentinel-hook was not found next to the app. Build it with: cargo build -p sentinel-hook",
            ));
        }
        let claude = self
            .host
            .claude
            .clone()
            .or_else(|| sentinel_ai_accounts::find_program("claude", workspace.root()))
            .and_then(|p| p.canonicalize().ok())
            .ok_or_else(|| unavailable("Claude Code was not found. Install it, then try again."))?;

        let temp = folder.join("tmp");
        for dir in [folder, &temp] {
            DirBuilder::new()
                .mode(0o700)
                .create(dir)
                .map_err(io_error)?;
        }
        let temp = temp.canonicalize().map_err(io_error)?;
        let write = |name: &str, mode: u32, body: &[u8]| {
            let path = folder.join(name);
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(&path)
                .and_then(|mut f| f.write_all(body))
                .map(|()| path)
                .map_err(io_error)
        };
        let settings = json!({
            "disableAllHooks": false,
            // The hook has answered before Claude Code would ask, so its own question would only repeat it.
            // A deny from the hook wins over these.
            "permissions": { "allow": OWN_PROMPTS_OFF },
            "hooks": { "PreToolUse": [{ "matcher": "*", "hooks": [{
                "type": "command",
                "command": quoted(&text(&hook)?),
                "timeout": HOOK_TIMEOUT_SECS,
                "onFailure": "block",
            }] }] },
        });
        let settings = write("settings.json", 0o600, settings.to_string().as_bytes())?;

        let token = random_token().map_err(|_| unavailable("No session token could be made."))?;
        let refused_at = Mutex::new(None::<Instant>);
        let (judge, log, id) = (
            Arc::clone(authorizer),
            Arc::clone(audit),
            session.id.clone(),
        );
        let allow: Allow = Box::new(move |host, port| {
            // A session that is ending closes its connections: that says nothing about the site.
            if !judge
                .session()
                .is_some_and(|s| s.id == id && s.state == SessionState::Active)
            {
                return false;
            }
            let allowed = judge.allows_egress(host, port);
            if !allowed
                && let Ok(mut last) = refused_at.lock()
                && last.is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
            {
                *last = Some(Instant::now());
                // No site name: it can carry data out into the log.
                let mut event = warning_event(
                    EventCategory::Enforcement,
                    "A connection to a site outside the contract was blocked.",
                    &utc_now(),
                    Provenance::Real,
                );
                event.session_id = Some(id.clone());
                let _ = log.record(&event);
            }
            allowed
        });
        let (port, proxy) = (self.host.proxy)(allow)
            .map_err(|_| unavailable("The network filter could not be started."))?;

        let args: Vec<OsString> = [
            "--settings",
            &text(&settings)?,
            // Only the settings above load: no user, project or local file can add or disable a hook.
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--mcp-config",
            r#"{"mcpServers":{}}"#,
            "--permission-mode",
            "default",
        ]
        .map(OsString::from)
        .into();
        let mut readable = vec![claude.clone()];
        // The executable is readable above. Its parent could be the user's
        // home or another directory containing unrelated private data.
        readable.extend([hook, settings]);
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(internal)?;
        let limits = Isolation {
            contract,
            workspace: &workspace,
            home: &home,
            temp_dir: &temp,
            readable: &readable,
            hook_socket: &hook_socket,
            proxy_port: port,
        };
        let argv = (self.host.isolate)(&limits, &claude, &args).map_err(|e| {
            let code = match e {
                IsolationError::UnsupportedPlatform => ErrorCode::UnsupportedPlatform,
                _ => ErrorCode::EnforcementUnavailable,
            };
            envelope(code, &format!("Claude was not started: {e}."))
        })?;
        if !(self.host.check)(&self.host.isolate, &limits) {
            return Err(unavailable(
                "Claude was not started: the limits did not hold when SENTINEL tried them on this computer.",
            ));
        }
        let session = self
            .sessions
            .lock()
            .registry
            .set_enforcement(&session.id, EnforcementStatus::Enforced)
            .map_err(|_| internal())?
            .clone();

        let listener = UnixListener::bind(socket)
            .and_then(|l| l.set_nonblocking(true).map(|()| l))
            .map_err(io_error)?;
        let proxy_url = format!("http://127.0.0.1:{port}");
        let temp_text = text(&temp)?;
        let env = [
            ("SENTINEL_SOCKET", text(&hook_socket)?),
            ("SENTINEL_SESSION_TOKEN", token.clone()),
            ("HTTPS_PROXY", proxy_url.clone()),
            ("HTTP_PROXY", proxy_url),
            ("NO_PROXY", String::new()),
            ("TMPDIR", temp_text.clone()),
            ("CLAUDE_CODE_TMPDIR", temp_text.clone()),
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".to_owned()),
            ("DISABLE_AUTOUPDATER", "1".to_owned()),
            ("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1".to_owned()),
        ];
        let launch = Launch {
            argv: argv
                .into_iter()
                .map(|a| a.into_string().map_err(|_| not_utf8()))
                .collect::<Result<_, _>>()?,
            cwd: session.workspace_root.clone(),
            env: env.map(|(n, v)| (n.to_owned(), v)).into(),
            socket: text(socket)?,
            temp: temp_text,
        };
        let body = serde_json::to_vec(&launch).map_err(|_| internal())?;
        write(LAUNCH_FILE, 0o600, &body)?;
        let script = format!(
            "#!/bin/sh\nexec {} --run-session {}\n",
            quoted(&text(&app)?),
            quoted(&text(folder)?)
        );
        let script = write("start.command", 0o700, script.as_bytes())?;

        authorizer.bind_session(session.clone(), token)?;
        self.sessions.lock().running = Some(Running {
            id: session.id.clone(),
            live: Live {
                authorizer: Arc::clone(authorizer),
                audit: Arc::clone(audit),
                folder: folder.to_owned(),
                temp,
                socket: socket.to_owned(),
                control: None,
                child: None,
                _proxy: proxy,
            },
        });
        Ok((listener, script))
    }
}
