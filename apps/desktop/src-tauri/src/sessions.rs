//! The chosen folder and the real sessions run in it. A session is `starting` until the launcher connects,
//! `active` while that connection is open, and the authorizer admits nobody outside `active`.
//!
//! Lock order: `AppState::changes`, then `Sessions::inner`, then the authorizer's own. The thread that
//! watches a launcher never takes `changes`.
#![cfg_attr(not(unix), allow(dead_code, unused_imports))]

#[cfg(unix)]
mod live;

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sentinel_audit::events::new_id;
use sentinel_ipc::utc_now;
use sentinel_sandbox::{EgressProxy, Isolation, IsolationError, isolated_argv};
use sentinel_sessions::SessionRegistry;
use sentinel_types::{
    EnforcementStatus, ErrorCode, ErrorEnvelope, EventEnvelope, Platform, ProtectedSession,
    Provenance, SecurityContract, SessionState, StopSessionRequest, WorkspaceStatus,
};
use serde_json::Value;

use crate::events::EventHub;
use crate::state::{internal, parse};
use crate::{AppState, envelope};

/// Sessions kept and listed.
pub const SESSION_LIMIT: usize = 50;
/// How long the launcher has to connect.
const START_WAIT: Duration = Duration::from_secs(30);

type Allow = Box<dyn Fn(&str, u16) -> bool + Send + Sync>;
pub type Isolate = Box<
    dyn Fn(&Isolation<'_>, &Path, &[OsString]) -> Result<Vec<OsString>, IsolationError>
        + Send
        + Sync,
>;
pub type Check = Box<dyn Fn(&Isolate, &Isolation<'_>) -> bool + Send + Sync>;
type Proxy = Box<dyn Fn(Allow) -> io::Result<(u16, Box<dyn Send>)> + Send + Sync>;
type Open = Box<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// What a session is launched with. A test seam: the app always uses `Host::default()`.
#[doc(hidden)]
pub struct Host {
    /// `None`: `runtime_dir()`.
    pub runtime_dir: Option<PathBuf>,
    /// The program run as the launcher. `None`: this one.
    pub app: Option<PathBuf>,
    /// `None`: `sentinel-hook` next to the app.
    pub hook: Option<PathBuf>,
    /// `None`: the installed `claude`.
    pub claude: Option<PathBuf>,
    pub isolate: Isolate,
    /// Tries the limits on this computer before the agent runs inside them.
    pub check: Check,
    pub proxy: Proxy,
    /// Opens the start script where the user sees it.
    pub open: Open,
    pub wait: Duration,
    /// Whether this operating system runs sessions.
    pub supported: bool,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            runtime_dir: None,
            app: None,
            hook: None,
            claude: None,
            isolate: Box::new(isolated_argv),
            #[cfg(unix)]
            check: Box::new(live::limits_hold),
            #[cfg(not(unix))]
            check: Box::new(|_, _| false),
            proxy: Box::new(|allow| {
                let proxy = EgressProxy::start(allow)?;
                Ok((proxy.port(), Box::new(proxy) as Box<dyn Send>))
            }),
            open: Box::new(|script| {
                let status = std::process::Command::new("/usr/bin/open")
                    .args(["-a", "Terminal"])
                    .arg(script)
                    .status()?;
                if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other("Terminal did not open"))
                }
            }),
            wait: START_WAIT,
            supported: cfg!(target_os = "macos"),
        }
    }
}

impl Host {
    fn app(&self) -> Option<PathBuf> {
        self.app.clone().or_else(|| std::env::current_exe().ok())
    }

    fn hook(&self) -> Option<PathBuf> {
        self.hook
            .clone()
            .or_else(|| Some(self.app()?.parent()?.join("sentinel-hook")))
    }

    #[cfg(unix)]
    fn runtime_dir(&self) -> Result<PathBuf, ErrorEnvelope> {
        let dir = match &self.runtime_dir {
            Some(dir) => dir.clone(),
            None => crate::runtime_dir().map_err(|why| envelope(ErrorCode::Internal, &why))?,
        };
        // Resolved, because the isolation limits compare real paths.
        dir.canonicalize().map_err(|_| internal())
    }
}

/// What the authorizer holds for a chosen folder with no session. `created` never allows anything.
pub(crate) fn placeholder(contract: &SecurityContract, workspace_root: &str) -> ProtectedSession {
    ProtectedSession {
        id: new_id("ses_"),
        agent_id: contract.agent_id.clone(),
        contract_id: contract.id.clone(),
        state: SessionState::Created,
        // Raised for one session once its own limits were tried and held.
        enforcement_level: EnforcementStatus::Advisory,
        platform: if cfg!(target_os = "macos") {
            Platform::Macos
        } else if cfg!(windows) {
            Platform::WindowsNative
        } else {
            Platform::Linux
        },
        workspace_root: workspace_root.to_owned(),
        started_at: None,
        stopped_at: None,
        error: None,
        provenance: Provenance::Real,
    }
}

/// The one session with a launcher.
struct Running {
    id: String,
    #[cfg(unix)]
    live: live::Live,
}

#[derive(Default)]
struct Inner {
    registry: SessionRegistry,
    /// Ids in the registry, oldest first.
    order: VecDeque<String>,
    /// The simulated session of an environment start, once something replaced it.
    retired: Option<ProtectedSession>,
    running: Option<Running>,
}

pub(crate) struct Sessions {
    inner: Mutex<Inner>,
    events: Arc<EventHub>,
}

impl Sessions {
    pub(crate) fn new(events: Arc<EventHub>) -> Self {
        Self {
            inner: Mutex::default(),
            events,
        }
    }

    // Every change is one assignment, so a poisoned lock still holds a usable state.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn changed(&self, session: &ProtectedSession) {
        self.events
            .publish(EventEnvelope::SessionChanged(session.clone()));
    }

    /// True while a real session is starting, active or stopping.
    pub(crate) fn is_running(&self) -> bool {
        self.lock().running.is_some()
    }

    /// Stops the running session, if there is one.
    pub(crate) fn stop_running(self: &Arc<Self>) {
        let id = self.lock().running.as_ref().map(|r| r.id.clone());
        if let Some(id) = id {
            // It may have ended in between: then there is nothing left to stop.
            let _ = self.stop(&id);
        }
    }

    fn stop(self: &Arc<Self>, id: &str) -> Result<ProtectedSession, ErrorEnvelope> {
        #[cfg(unix)]
        return live::stop(self, id);
        // Nothing can have been started on this platform.
        #[cfg(not(unix))]
        {
            let _ = id;
            Err(envelope(ErrorCode::NotFound, "Session not found."))
        }
    }

    /// Records that `session`, a simulated one, was replaced.
    fn retire(&self, mut session: ProtectedSession) {
        if session.provenance == Provenance::Real || session.state == SessionState::Created {
            return;
        }
        session.state = SessionState::Stopped;
        session.stopped_at = Some(utc_now());
        self.changed(&session);
        self.lock().retired = Some(session);
    }
}

impl AppState {
    pub fn get_workspace(&self) -> Result<WorkspaceStatus, ErrorEnvelope> {
        let root = self
            .current()
            .and_then(|a| a.workspace_root().map(str::to_owned));
        Ok(WorkspaceStatus {
            workspace_root: root,
            provenance: if self.is_from_env() {
                Provenance::Simulated
            } else {
                Provenance::Real
            },
        })
    }

    /// The current session first, then newest first.
    pub fn list_sessions(&self) -> Result<Vec<ProtectedSession>, ErrorEnvelope> {
        let current = self.current().and_then(|a| a.session());
        let inner = self.sessions.lock();
        // Real sessions come from the registry; only a simulated one is taken from the authorizer.
        let mut all: Vec<ProtectedSession> = current
            .filter(|s| s.state != SessionState::Created && s.provenance != Provenance::Real)
            .into_iter()
            .collect();
        all.extend(
            inner
                .order
                .iter()
                .rev()
                .filter_map(|id| inner.registry.get(id))
                .cloned(),
        );
        if let Some(retired) = &inner.retired
            && !all.iter().any(|s| s.id == retired.id)
        {
            all.push(retired.clone());
        }
        all.truncate(SESSION_LIMIT);
        Ok(all)
    }

    /// `stopping` for a running session; `failed` for one that had not started yet.
    pub fn stop_session(&self, request: Value) -> Result<ProtectedSession, ErrorEnvelope> {
        let req: StopSessionRequest = parse(request)?;
        let simulated = self.current().and_then(|a| a.session()).is_some_and(|s| {
            s.id == req.session_id
                && s.state != SessionState::Created
                && s.provenance != Provenance::Real
        });
        if simulated {
            return Err(envelope(
                ErrorCode::SessionStateInvalid,
                "This is a simulated session: there is no agent to stop.",
            ));
        }
        self.sessions.stop(&req.session_id)
    }

    /// App exit: ends the session and removes the server this state started.
    pub fn shutdown(&self) {
        #[cfg(unix)]
        live::abandon(&self.sessions);
        if let Ok(mut server) = self.server.lock() {
            server.1.take();
        }
    }

    #[cfg(not(unix))]
    pub fn set_workspace(&self, _request: Value) -> Result<WorkspaceStatus, ErrorEnvelope> {
        Err(envelope(
            ErrorCode::UnsupportedPlatform,
            "Sessions are not supported on this operating system yet.",
        ))
    }

    #[cfg(not(unix))]
    pub fn start_session(&self, _request: Value) -> Result<ProtectedSession, ErrorEnvelope> {
        Err(envelope(
            ErrorCode::UnsupportedPlatform,
            "Sessions are not supported on this operating system yet.",
        ))
    }
}
