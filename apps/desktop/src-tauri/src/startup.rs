//! Starts the hook server from the environment. Any problem leaves the server off, so approvals fail closed.
//! Unix only: on other platforms nothing starts and the approval commands return `transport_unavailable`.

#[cfg(unix)]
mod unix {
    use std::fs;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, OnceLock, RwLock, Weak};

    use sentinel_audit::events::{
        approval_event, decision_event, new_id, outside_content_lock_event, session_started_event,
        warning_event,
    };
    use sentinel_ipc::server::{ServerHandle, Slot, bind, load_active_contract};
    use sentinel_ipc::simulated_session;
    use sentinel_ipc::{Authorizer, DEFAULT_APPROVAL_WINDOW_SECS, Rejection, utc_now};
    use sentinel_sandbox::Workspace;
    use sentinel_types::{EventCategory, ProtectedSession, Provenance, SecurityContract};

    use crate::AuditStore;

    unsafe extern "C" {
        safe fn geteuid() -> u32;
    }

    /// A running hook server. Dropping `server` removes the socket and token file this app created.
    pub struct Hook {
        pub authorizer: Arc<Authorizer>,
        /// What the server answers with. The app replaces it when the folder changes.
        pub slot: Slot,
        pub server: ServerHandle,
        pub socket: PathBuf,
        pub token_file: PathBuf,
    }

    /// `<temp dir>/sentinel-<euid>`, mode 0700, owned by this user. Anything else is refused,
    /// so another user cannot pre-create the directory and read the socket path.
    pub fn runtime_dir() -> Result<PathBuf, String> {
        let uid = geteuid();
        let dir = std::env::temp_dir().join(format!("sentinel-{uid}"));
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("Cannot create SENTINEL's runtime folder ({e}).")),
        }
        let meta = fs::symlink_metadata(&dir)
            .map_err(|e| format!("Cannot inspect SENTINEL's runtime folder ({e})."))?;
        if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
            return Err(format!(
                "SENTINEL's runtime folder {} is not private to you. Remove it, then restart SENTINEL.",
                dir.display()
            ));
        }
        Ok(dir)
    }

    /// Loads the active contract, builds a simulated session over `workspace` and serves
    /// `hook.sock` and `hook.token` inside `dir`, replacing only what a dead instance left. Every final decision, approval
    /// change and pre-auth refusal is appended to `audit`; a decision that cannot be recorded is answered deny; notices and refusals only log.
    pub fn start_hook_server(
        contract: &Path,
        workspace: &Path,
        dir: &Path,
        window_secs: u32,
        audit: Arc<AuditStore>,
    ) -> Result<Hook, String> {
        let contract = load_active_contract(contract)?;
        let workspace_root = workspace
            .to_str()
            .ok_or(
                "SENTINEL_WORKSPACE is not valid UTF-8. Use another folder, then restart SENTINEL.",
            )?
            .to_owned();
        let mut session = simulated_session(&contract, &workspace_root);
        // One id per run, so a session report does not mix runs.
        session.id = new_id("ses_");
        let workspace = Workspace::new(workspace).map_err(|_| {
            "SENTINEL_WORKSPACE must be the full path of an existing folder. Fix it, then restart SENTINEL."
        })?;
        let (socket, token_file) = (dir.join("hook.sock"), dir.join("hook.token"));
        let bound = bind(&socket, &token_file)?;
        // A failure is printed by `record`; every later decision still has to be recorded or deny.
        let _ = audit.record(&session_started_event(&session, &utc_now()));
        let authorizer = build_authorizer(
            session,
            contract,
            bound.token.clone(),
            workspace,
            window_secs,
            audit,
        );
        let slot: Slot = Arc::new(RwLock::new(Some(Arc::clone(&authorizer))));
        let server = bound.serve_slot(Arc::clone(&slot), |_, _| {});
        Ok(Hook {
            authorizer,
            slot,
            server,
            socket,
            token_file,
        })
    }

    /// An authorizer whose decisions, approvals, lock and refusals go to `audit`.
    pub(crate) fn build_authorizer(
        session: ProtectedSession,
        contract: SecurityContract,
        token: String,
        workspace: Workspace,
        window_secs: u32,
        audit: Arc<AuditStore>,
    ) -> Arc<Authorizer> {
        // Events carry the provenance of the session at that moment, which changes under this authorizer.
        let this: Arc<OnceLock<Weak<Authorizer>>> = Arc::default();
        let provenance = |this: &OnceLock<Weak<Authorizer>>| {
            this.get()
                .and_then(Weak::upgrade)
                .and_then(|a| a.session())
                .map_or(Provenance::Simulated, |s| s.provenance)
        };
        let (on_lock, on_decision) = (Arc::clone(&audit), Arc::clone(&audit));
        let (on_notice, on_reject) = (Arc::clone(&audit), audit);
        let (at_lock, at_notice, at_reject) =
            (Arc::clone(&this), Arc::clone(&this), Arc::clone(&this));
        let authorizer = Arc::new(
            Authorizer::new(session, contract, token, workspace)
                .with_approval_window(window_secs)
                .with_decision_observer(move |session_id, d| {
                    on_decision.record(&decision_event(session_id, d))
                })
                .with_approval_notice_observer(move |n| {
                    let _ = on_notice.record(&approval_event(
                        &n.session_id,
                        &n.approval_id,
                        n.status,
                        &utc_now(),
                        provenance(&at_notice),
                    ));
                })
                // Turning on only tightens, so a failed record changes nothing.
                .with_outside_content_observer(move |session_id| {
                    let _ = on_lock.record(&outside_content_lock_event(
                        session_id,
                        true,
                        &utc_now(),
                        provenance(&at_lock),
                    ));
                })
                // Anyone who can reach the socket can add these, so they are plain warnings, not decisions.
                .with_rejection_observer(move |why| {
                    let message = match why {
                        Rejection::UnsupportedVersion => {
                            "Hook request refused: unsupported protocol version."
                        }
                        Rejection::InvalidToken => "Hook request refused: invalid session token.",
                    };
                    let _ = on_reject.record(&warning_event(
                        EventCategory::Integration,
                        message,
                        &utc_now(),
                        provenance(&at_reject),
                    ));
                }),
        );
        let _ = this.set(Arc::downgrade(&authorizer));
        authorizer
    }

    pub fn from_env(audit: Arc<AuditStore>) -> Result<Hook, String> {
        let var = |name: &str, what: &str| {
            std::env::var_os(name).map(PathBuf::from).ok_or_else(|| {
                format!("{name} is not set. Set it to {what}, then restart SENTINEL.")
            })
        };
        let contract = var("SENTINEL_CONTRACT", "the path of an active contract file")?;
        let workspace = var(
            "SENTINEL_WORKSPACE",
            "the full path of the folder the agent works in",
        )?;
        start_hook_server(
            &contract,
            &workspace,
            &runtime_dir()?,
            DEFAULT_APPROVAL_WINDOW_SECS,
            audit,
        )
    }
}

#[cfg(unix)]
pub(crate) use unix::build_authorizer;
#[cfg(unix)]
pub use unix::{Hook, runtime_dir, start_hook_server};

/// What the app holds for the hook server until it exits.
#[cfg(unix)]
pub type ServerGuard = sentinel_ipc::server::ServerHandle;
#[cfg(not(unix))]
pub struct ServerGuard;

/// Opens the audit log in `data_dir`, then starts the hook server when `SENTINEL_CONTRACT` and
/// `SENTINEL_WORKSPACE` allow it. With neither set, it waits for `set_workspace`. Decisions must be recorded, so the server does not start without the log.
/// Prints the socket and token-file paths to stderr, never the token. Why it did not start goes to stderr
/// and into the `transport_unavailable` errors.
pub fn start_from_env(data_dir: &std::path::Path) -> (crate::AppState, Option<ServerGuard>) {
    use std::sync::Arc;

    let off = |reason: String| {
        eprintln!("sentinel-desktop: hook server not started: {reason}");
        crate::AppState::new(None).with_startup_error(reason)
    };
    let audit = match crate::AuditStore::open(data_dir) {
        Ok(audit) => Arc::new(audit),
        Err(reason) => {
            return (
                off(format!(
                    "The audit log could not be opened ({reason}). Make the data folder writable, then restart SENTINEL."
                )),
                None,
            );
        }
    };
    eprintln!(
        "sentinel-desktop: audit log {}",
        data_dir.join(crate::AUDIT_FILE).display()
    );
    // Neither variable: the folder is chosen in the app.
    #[cfg(unix)]
    if ["SENTINEL_CONTRACT", "SENTINEL_WORKSPACE"]
        .iter()
        .all(|name| std::env::var_os(name).is_none())
    {
        return (crate::AppState::new(None).with_audit(audit), None);
    }
    #[cfg(unix)]
    let reason = match unix::from_env(Arc::clone(&audit)) {
        Ok(hook) => {
            eprintln!(
                "sentinel-desktop: hook socket {} (token file {}); simulated session, not protection",
                hook.socket.display(),
                hook.token_file.display()
            );
            return (
                crate::AppState::from_slot(hook.slot, Some(hook.socket)).with_audit(audit),
                Some(hook.server),
            );
        }
        Err(reason) => reason,
    };
    #[cfg(not(unix))]
    let reason = "Connecting to an agent is not supported on this operating system yet.".to_owned();
    (off(reason).with_audit(audit), None)
}
