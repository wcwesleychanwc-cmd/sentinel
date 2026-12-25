//! Real sessions end to end: the real hook server, the real launcher binary and real processes. A shell
//! script stands in for Claude, and the isolation limits and proxy are replaced through `Host`. Terminal is
//! never opened and no prompt is sent anywhere. Synthetic data only.
#![cfg(unix)]

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Scratch, code, hook_request, wait_pending};
use sentinel_desktop::{AppState, AuditStore, Host, Sink};
use sentinel_sandbox::IsolationError;
use sentinel_types::{
    Effect, EnforcementStatus, ErrorCode, EventCategory, EventEnvelope, ProtectedSession,
    Provenance, SecurityEvent, SessionState,
};
use serde_json::{Value, json};

const APP: &str = env!("CARGO_BIN_EXE_sentinel-desktop");
const PLANTED: &str = "synthetic-planted-secret";

type Allow = Box<dyn Fn(&str, u16) -> bool + Send + Sync>;

/// What the fakes saw.
#[derive(Default)]
struct Seen {
    launchers: Mutex<Vec<Child>>,
    scripts: Mutex<Vec<PathBuf>>,
    allow: Mutex<Option<Allow>>,
    proxies_dropped: Mutex<u32>,
}

struct Proxy(Arc<Seen>);

impl Drop for Proxy {
    fn drop(&mut self) {
        *self.0.proxies_dropped.lock().unwrap() += 1;
    }
}

struct Options {
    /// The last line of the fake agent.
    agent: &'static str,
    /// Whether "Terminal" runs the start script.
    open: bool,
    wait: Duration,
    supported: bool,
    isolation_fails: Option<IsolationError>,
    /// Use the real proxy and the real check of the limits.
    real_limits: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            agent: "exec sleep 30",
            open: true,
            wait: Duration::from_secs(10),
            supported: true,
            isolation_fails: None,
            real_limits: false,
        }
    }
}

struct Rig {
    state: AppState,
    seen: Arc<Seen>,
    audit: Arc<AuditStore>,
    scratch: Scratch,
}

fn executable(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

/// An app with no folder chosen yet.
fn bare(options: Options) -> Rig {
    let scratch = Scratch::new();
    let dir = scratch.0.clone();
    // A quote and a space, so a quoting mistake shows.
    let bin = dir.join("it's bin");
    fs::create_dir(&bin).unwrap();
    fs::DirBuilder::new()
        .mode(0o700)
        .create(dir.join("run"))
        .unwrap();
    executable(
        &bin.join("claude"),
        &format!(
            "#!/bin/sh\nenv > env.part && mv env.part env.txt\necho $$ > pid.part && mv pid.part pid\n{}\n",
            options.agent
        ),
    );
    executable(&bin.join("sentinel-hook"), "#!/bin/sh\nexit 2\n");

    let seen = Arc::new(Seen::default());
    let (for_proxy, for_open) = (Arc::clone(&seen), Arc::clone(&seen));
    let (open, fails) = (options.open, options.isolation_fails);
    let host = Host {
        runtime_dir: Some(dir.join("run")),
        app: Some(APP.into()),
        hook: Some(bin.join("sentinel-hook")),
        claude: Some(bin.join("claude")),
        // The stand-in has no limits, so the real check of it must fail.
        check: if options.real_limits {
            Host::default().check
        } else {
            Box::new(|_, _| true)
        },
        isolate: Box::new(move |_, program, args| match fails {
            Some(error) => Err(error),
            None => Ok(std::iter::once(program.as_os_str().to_owned())
                .chain(args.iter().cloned())
                .collect()),
        }),
        proxy: Box::new(move |allow| {
            if options.real_limits {
                return (Host::default().proxy)(allow);
            }
            *for_proxy.allow.lock().unwrap() = Some(allow);
            Ok((
                45678,
                Box::new(Proxy(Arc::clone(&for_proxy))) as Box<dyn Send>,
            ))
        }),
        open: Box::new(move |script| {
            for_open.scripts.lock().unwrap().push(script.to_owned());
            if open {
                let child = Command::new(script)
                    .env("SYNTHETIC_API_KEY", PLANTED)
                    .env("ANTHROPIC_API_KEY", PLANTED)
                    .env("http_proxy", PLANTED)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()?;
                for_open.launchers.lock().unwrap().push(child);
            }
            Ok(())
        }),
        wait: options.wait,
        supported: options.supported,
    };
    let audit = Arc::new(AuditStore::open(&dir.join("data")).unwrap());
    let state = AppState::new(None)
        .with_audit(Arc::clone(&audit))
        .with_host(host);
    Rig {
        state,
        seen,
        audit,
        scratch,
    }
}

/// A chosen folder and a contract that allows `ls` and gates `git`.
fn rig_with(options: Options) -> Rig {
    let rig = bare(options);
    rig.choose(&rig.scratch.workspace()).unwrap();
    rig.contract();
    rig
}

fn rig() -> Rig {
    rig_with(Options::default())
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.state.shutdown();
        // The launcher ends the agent once the app side closes, so it gets the time to.
        for child in self.seen.launchers.lock().unwrap().iter_mut() {
            let deadline = Instant::now() + Duration::from_secs(10);
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        // Every test checks that no agent outlives its session.
        if let Ok(pid) = fs::read_to_string(self.scratch.workspace().join("pid"))
            && !std::thread::panicking()
        {
            eventually("no agent is left", || (!alive(pid.trim())).then_some(()));
        }
    }
}

fn eventually<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = f() {
            return found;
        }
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn alive(pid: &str) -> bool {
    Command::new("/bin/kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

impl Rig {
    fn choose(&self, folder: &Path) -> Result<(), sentinel_types::ErrorEnvelope> {
        self.state
            .set_workspace(json!({ "workspaceRoot": folder }))
            .map(|_| ())
    }

    fn agent(&self) -> String {
        self.state.list_agents().unwrap()[0].id.clone()
    }

    fn accept(&self) -> Value {
        let rule = |effect: &str, resource: &str| {
            json!({ "effect": effect, "actionKind": "shell_exec", "resource": resource,
                    "enabled": true })
        };
        json!({ "agentId": self.agent(), "name": "synthetic", "userConfirmed": true,
                "rules": [rule("allow", "ls"), rule("require_approval", "git")] })
    }

    fn contract(&self) -> String {
        self.state.create_contract(self.accept()).unwrap().id
    }

    fn current_contract(&self) -> String {
        self.state.list_contracts(json!({})).unwrap()[0].id.clone()
    }

    fn request(&self) -> Value {
        json!({ "agentId": self.agent(), "contractId": self.current_contract(),
                "workspaceRoot": self.scratch.workspace() })
    }

    fn start(&self) -> ProtectedSession {
        self.state.start_session(self.request()).unwrap()
    }

    fn session(&self, id: &str) -> ProtectedSession {
        self.state
            .list_sessions()
            .unwrap()
            .into_iter()
            .find(|s| s.id == id)
            .unwrap()
    }

    fn reaches(&self, id: &str, state: SessionState) -> ProtectedSession {
        eventually(&format!("{state:?}"), || {
            Some(self.session(id)).filter(|s| s.state == state)
        })
    }

    /// Starts and waits until the fake agent runs. Returns the session and the agent's pid.
    fn running(&self) -> (ProtectedSession, String) {
        let _ = fs::remove_file(self.scratch.workspace().join("pid"));
        let session = self.start();
        let pid = eventually("the agent runs", || {
            fs::read_to_string(self.scratch.workspace().join("pid")).ok()
        });
        (session, pid.trim().to_owned())
    }

    fn agent_env(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.scratch.workspace().join("env.txt"))
            .unwrap()
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name}=")).map(str::to_owned))
    }

    fn token(&self) -> String {
        self.agent_env("SENTINEL_SESSION_TOKEN").unwrap()
    }

    fn ask(&self, token: &str, command: &str) -> Effect {
        let mut request = hook_request(&self.scratch.workspace(), command);
        request.session_token = token.to_owned();
        let mut stream = UnixStream::connect(self.scratch.0.join("run/hook.sock")).unwrap();
        writeln!(stream, "{}", serde_json::to_string(&request).unwrap()).unwrap();
        let mut reply = String::new();
        BufReader::new(stream).read_line(&mut reply).unwrap();
        serde_json::from_str::<sentinel_ipc::HookResponse>(&reply)
            .unwrap()
            .effect
    }

    fn events(&self) -> Vec<SecurityEvent> {
        self.state
            .get_audit_history(json!({ "limit": 200 }))
            .unwrap()
            .items
    }

    fn folder(&self, id: &str) -> PathBuf {
        self.scratch.0.join("run").join(id)
    }

    fn launcher_output(&self) -> String {
        let mut child = self.seen.launchers.lock().unwrap().pop().unwrap();
        child.wait().unwrap();
        let mut out = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut out)
            .unwrap();
        out
    }
}

#[test]
fn a_session_starts_runs_and_stops_without_leaking_its_token() {
    let rig = rig();
    let (session, pid) = rig.running();
    assert_eq!(
        (session.state, session.provenance),
        (SessionState::Starting, Provenance::Real)
    );
    let active = rig.reaches(&session.id, SessionState::Active);
    assert_eq!(active.enforcement_level, EnforcementStatus::Enforced);
    assert_eq!(rig.state.list_sessions().unwrap()[0].id, session.id);

    // The agent's environment: ours is there, the planted secrets are not.
    let token = rig.token();
    assert_eq!(token.len(), 64);
    let env = fs::read_to_string(rig.scratch.workspace().join("env.txt")).unwrap();
    assert!(!env.contains(PLANTED), "{env}");
    for name in ["HTTPS_PROXY", "HTTP_PROXY"] {
        assert_eq!(rig.agent_env(name).unwrap(), "http://127.0.0.1:45678");
    }
    assert_eq!(rig.agent_env("NO_PROXY").unwrap(), "");
    let temp = rig.folder(&session.id).join("tmp");
    for name in ["TMPDIR", "CLAUDE_CODE_TMPDIR"] {
        assert_eq!(rig.agent_env(name).unwrap(), temp.to_str().unwrap());
    }
    for name in [
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
        "DISABLE_AUTOUPDATER",
        "CLAUDE_CODE_DISABLE_FILE_MENTIONS",
    ] {
        assert_eq!(rig.agent_env(name).unwrap(), "1");
    }

    // Deny by default, over the real socket.
    assert_eq!(rig.ask(&token, "ls"), Effect::Allow);
    assert_eq!(rig.ask(&token, "rm -rf x"), Effect::Deny);

    let folder = rig.folder(&session.id);
    assert!(!folder.join("launch.json").exists(), "read once");
    for (file, mode) in [("", 0o700), ("tmp", 0o700), ("settings.json", 0o600)] {
        let found = fs::metadata(folder.join(file)).unwrap().permissions();
        assert_eq!(found.mode() & 0o777, mode, "{file}");
    }
    let settings: Value =
        serde_json::from_slice(&fs::read(folder.join("settings.json")).unwrap()).unwrap();
    assert_eq!(settings["disableAllHooks"], false);
    // No Claude Code question on top of SENTINEL's: tool names only, never a mode that skips the hook.
    assert!(
        settings["permissions"]["allow"]
            .as_array()
            .unwrap()
            .contains(&json!("Bash"))
    );
    assert_eq!(settings["permissions"].as_object().unwrap().len(), 1);
    let hook = &settings["hooks"]["PreToolUse"][0];
    assert_eq!(hook["matcher"], "*");
    assert_eq!(hook["hooks"][0]["timeout"], 150);
    assert_eq!(hook["hooks"][0]["onFailure"], "block");
    let command = hook["hooks"][0]["command"].as_str().unwrap();
    let ran = Command::new("/bin/sh")
        .args(["-c", command])
        .status()
        .unwrap();
    assert_eq!(ran.code(), Some(2), "the quoted hook path runs");

    let ps = Command::new("/bin/ps")
        .args(["-axww", "-o", "command"])
        .output()
        .unwrap();
    let ps = String::from_utf8_lossy(&ps.stdout);
    assert!(ps.contains("--run-session"), "the launcher is listed");
    assert!(!ps.contains(&token));
    for file in ["start.command", "settings.json"] {
        assert!(
            !fs::read_to_string(folder.join(file))
                .unwrap()
                .contains(&token)
        );
    }

    let stopping = rig
        .state
        .stop_session(json!({ "sessionId": session.id }))
        .unwrap();
    assert_eq!(stopping.state, SessionState::Stopping);
    let stopped = rig.reaches(&session.id, SessionState::Stopped);
    assert!(stopped.stopped_at.is_some());
    eventually("the agent is gone", || (!alive(&pid)).then_some(()));
    assert!(!folder.exists());
    assert_eq!(*rig.seen.proxies_dropped.lock().unwrap(), 1);
    assert_eq!(rig.ask(&token, "ls"), Effect::Deny, "after the end");

    let out = rig.launcher_output();
    assert!(out.contains("SENTINEL session: Claude can only use what your contract allows."));
    assert!(
        out.contains("SENTINEL session ended: SENTINEL stopped it."),
        "{out}"
    );
    assert!(!out.contains(&token));

    let events = rig.events();
    for message in ["Session started.", "Session stopped."] {
        let event = events.iter().find(|e| e.message == message).unwrap();
        assert_eq!(event.session_id.as_deref(), Some(session.id.as_str()));
        assert_eq!(event.provenance, Provenance::Real);
    }
    let report = rig
        .state
        .export_evidence_report(json!({ "format": "json" }))
        .unwrap();
    let report = fs::read_to_string(report.output_path.unwrap()).unwrap();
    assert!(!report.contains(&token) && !report.contains(PLANTED));
    assert!(!serde_json::to_string(&events).unwrap().contains(&token));
}

#[test]
fn an_agent_that_exits_ends_its_session() {
    let rig = rig_with(Options {
        agent: "exit 3",
        ..Options::default()
    });
    let session = rig.start();
    rig.reaches(&session.id, SessionState::Stopped);
    assert!(rig.launcher_output().contains("Claude exited with code 3."));
    assert!(!rig.folder(&session.id).exists());
}

#[test]
fn an_agent_that_cannot_be_executed_fails_the_session() {
    let rig = rig();
    fs::write(rig.scratch.0.join("it's bin/claude"), "#!/no/such/shell\n").unwrap();
    let session = rig.start();
    let failed = rig.reaches(&session.id, SessionState::Failed);
    assert_eq!(
        failed.error.unwrap().message,
        "Claude could not be started."
    );
}

#[test]
fn a_stopping_session_is_denied_and_a_stubborn_agent_is_killed() {
    let rig = rig_with(Options {
        agent: "trap '' TERM; exec sleep 30",
        ..Options::default()
    });
    let (session, pid) = rig.running();
    let token = rig.token();
    rig.state
        .stop_session(json!({ "sessionId": session.id }))
        .unwrap();
    assert_eq!(rig.ask(&token, "ls"), Effect::Deny);
    assert_eq!(rig.session(&session.id).state, SessionState::Stopping);
    assert!(alive(&pid), "it ignored the first signal");
    assert_eq!(
        code(rig.state.stop_session(json!({ "sessionId": session.id }))),
        ErrorCode::SessionStateInvalid
    );
    assert_eq!(
        code(rig.state.start_session(rig.request())),
        ErrorCode::Conflict
    );
    rig.reaches(&session.id, SessionState::Stopped);
    eventually("the agent is gone", || (!alive(&pid)).then_some(()));
}

#[test]
fn a_killed_launcher_ends_the_session_and_the_agent() {
    let rig = rig();
    let (session, pid) = rig.running();
    rig.reaches(&session.id, SessionState::Active);
    // The launcher reports the agent's id just after starting it.
    std::thread::sleep(Duration::from_secs(1));
    rig.seen.launchers.lock().unwrap()[0].kill().unwrap();
    rig.reaches(&session.id, SessionState::Stopped);
    eventually("the agent is gone", || (!alive(&pid)).then_some(()));
}

#[test]
fn closing_the_app_side_ends_the_agent() {
    let rig = rig();
    let (session, pid) = rig.running();
    rig.reaches(&session.id, SessionState::Active);
    rig.state.shutdown();
    assert_eq!(rig.session(&session.id).state, SessionState::Stopped);
    assert!(!rig.folder(&session.id).exists());
    eventually("the agent is gone", || (!alive(&pid)).then_some(()));
    assert!(rig.launcher_output().contains("SENTINEL stopped it."));
}

#[test]
fn no_launcher_fails_the_session_and_a_late_one_is_refused() {
    let rig = rig_with(Options {
        open: false,
        wait: Duration::from_millis(300),
        ..Options::default()
    });
    let session = rig.start();
    let failed = rig.reaches(&session.id, SessionState::Failed);
    let error = failed.error.unwrap();
    assert_eq!(
        (error.code, error.message.as_str()),
        (
            ErrorCode::EnforcementUnavailable,
            "Claude did not start in time."
        )
    );
    assert!(!rig.folder(&session.id).exists());
    let late = Command::new(APP)
        .arg("--run-session")
        .arg(rig.folder(&session.id))
        .output()
        .unwrap();
    assert!(!late.status.success());
    assert!(String::from_utf8_lossy(&late.stdout).contains("nothing was started"));
    assert!(!rig.scratch.workspace().join("pid").exists());
    assert!(rig.events().iter().any(|e| e.message == "Session failed."));
    // A failed start blocks nothing.
    assert_eq!(rig.start().state, SessionState::Starting);
}

#[test]
fn a_launcher_that_read_its_orders_too_late_starts_nothing() {
    let rig = rig_with(Options {
        open: false,
        ..Options::default()
    });
    let session = rig.start();
    // What such a launcher holds: the launch file, read before the session was stopped.
    let orders = fs::read(rig.folder(&session.id).join("launch.json")).unwrap();
    let stopped = rig
        .state
        .stop_session(json!({ "sessionId": session.id }))
        .unwrap();
    assert_eq!(stopped.state, SessionState::Failed);
    let copy = rig.scratch.0.join("copy");
    fs::create_dir(&copy).unwrap();
    fs::write(copy.join("launch.json"), orders).unwrap();
    let late = Command::new(APP)
        .arg("--run-session")
        .arg(&copy)
        .output()
        .unwrap();
    assert!(!late.status.success());
    assert!(!copy.join("launch.json").exists());
    assert!(!rig.scratch.workspace().join("pid").exists());
}

#[test]
fn a_session_that_is_starting_answers_nobody_and_its_token_dies_with_it() {
    let rig = rig_with(Options {
        open: false,
        ..Options::default()
    });
    let token_of = |id: &str| {
        let launch: Value =
            serde_json::from_slice(&fs::read(rig.folder(id).join("launch.json")).unwrap()).unwrap();
        let env = launch["env"].as_array().unwrap();
        let found = env
            .iter()
            .find(|v| v[0] == "SENTINEL_SESSION_TOKEN")
            .unwrap();
        found[1].as_str().unwrap().to_owned()
    };
    let first = rig.start();
    let old = token_of(&first.id);
    assert_eq!(rig.ask(&old, "ls"), Effect::Deny, "starting");
    let denied = rig.events();
    assert!(
        denied
            .iter()
            .any(|e| e.category == EventCategory::Decision
                && e.message.contains("session_not_active"))
    );
    assert_eq!(
        code(rig.state.start_session(rig.request())),
        ErrorCode::Conflict
    );
    rig.state
        .stop_session(json!({ "sessionId": first.id }))
        .unwrap();

    let second = rig.start();
    assert_ne!(token_of(&second.id), old);
    assert_eq!(rig.ask(&old, "ls"), Effect::Deny);
    assert!(
        rig.events()
            .iter()
            .any(|e| e.message == "Hook request refused: invalid session token.")
    );
}

#[test]
fn a_session_never_starts_without_its_limits() {
    for (fails, expected) in [
        (
            IsolationError::Unavailable,
            ErrorCode::EnforcementUnavailable,
        ),
        (
            IsolationError::Unrepresentable,
            ErrorCode::EnforcementUnavailable,
        ),
        (
            IsolationError::UnsupportedPlatform,
            ErrorCode::UnsupportedPlatform,
        ),
    ] {
        let rig = rig_with(Options {
            isolation_fails: Some(fails),
            ..Options::default()
        });
        let session = rig.start();
        assert_eq!(session.state, SessionState::Failed);
        assert_eq!(session.error.unwrap().code, expected);
        assert!(rig.seen.scripts.lock().unwrap().is_empty(), "never opened");
        assert!(!rig.folder(&session.id).exists());
        assert_eq!(*rig.seen.proxies_dropped.lock().unwrap(), 1);
        assert_eq!(fs::read_dir(rig.scratch.0.join("run")).unwrap().count(), 3);
    }
}

#[test]
fn a_missing_hook_program_fails_the_session() {
    let rig = rig();
    fs::remove_file(rig.scratch.0.join("it's bin/sentinel-hook")).unwrap();
    let error = rig.start().error.unwrap();
    assert_eq!(error.code, ErrorCode::EnforcementUnavailable);
    assert_eq!(
        error.message,
        "sentinel-hook was not found next to the app. Build it with: cargo build -p sentinel-hook"
    );
}

#[test]
fn a_blocked_connection_is_recorded_once_and_without_the_site() {
    let rig = rig();
    let (session, _) = rig.running();
    rig.reaches(&session.id, SessionState::Active);
    let guard = rig.seen.allow.lock().unwrap();
    let allow = guard.as_ref().unwrap();
    for _ in 0..3 {
        assert!(!allow("stolen-data.attacker.example", 443));
    }
    let events = rig.events();
    let blocked: Vec<_> = events
        .iter()
        .filter(|e| e.category == EventCategory::Enforcement)
        .collect();
    assert_eq!(blocked.len(), 1);
    assert_eq!(
        blocked[0].message,
        "A connection to a site outside the contract was blocked."
    );
    assert_eq!(blocked[0].session_id.as_deref(), Some(session.id.as_str()));
    assert!(!serde_json::to_string(&events).unwrap().contains("attacker"));
}

#[test]
fn a_connection_closed_by_the_end_is_not_recorded_as_blocked() {
    let rig = rig();
    let (session, _) = rig.running();
    rig.reaches(&session.id, SessionState::Active);
    rig.state
        .stop_session(json!({ "sessionId": session.id }))
        .unwrap();
    let guard = rig.seen.allow.lock().unwrap();
    assert!(!guard.as_ref().unwrap()("api.anthropic.com", 443));
    let events = rig.events();
    assert!(
        events
            .iter()
            .all(|e| e.category != EventCategory::Enforcement)
    );
}

#[test]
fn revoking_the_contract_ends_the_session_and_narrowing_does_not() {
    let rig = rig();
    let (session, pid) = rig.running();
    rig.reaches(&session.id, SessionState::Active);
    assert_eq!(
        code(rig.state.create_contract(rig.accept())),
        ErrorCode::Conflict
    );
    assert_eq!(
        code(rig.choose(&rig.scratch.workspace()).map(|()| 0)),
        ErrorCode::Conflict
    );
    let contract = rig.current_contract();
    rig.state
        .tighten_contract(json!({ "contractId": contract, "attackIds": ["delete_everything"] }))
        .unwrap();
    let allow = rig.state.list_contracts(json!({})).unwrap()[0].rules[0]
        .id
        .clone();
    rig.state
        .revoke_permissions(json!({ "contractId": contract, "ruleIds": [allow] }))
        .unwrap();
    assert_eq!(rig.session(&session.id).state, SessionState::Active);
    assert_eq!(rig.ask(&rig.token(), "ls"), Effect::Deny);

    rig.state
        .revoke_permissions(json!({ "contractId": contract }))
        .unwrap();
    rig.reaches(&session.id, SessionState::Stopped);
    eventually("the agent is gone", || (!alive(&pid)).then_some(()));
    let ends: Vec<_> = rig
        .events()
        .into_iter()
        .map(|e| e.message)
        .filter(|m| m.starts_with("Session stopped"))
        .collect();
    assert_eq!(ends, ["Session stopped."], "once, when it really ended");
    assert_eq!(
        code(rig.state.start_session(rig.request())),
        ErrorCode::ContractInvalid
    );

    // A new contract after a session: nothing is active until start_session.
    rig.contract();
    let sessions = rig.state.list_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].state, SessionState::Stopped);
    assert_eq!(rig.ask(&rig.token(), "ls"), Effect::Deny);
    let (next, _) = rig.running();
    assert_eq!(rig.state.list_sessions().unwrap()[0].id, next.id);
    assert_eq!(rig.state.list_sessions().unwrap()[1].id, session.id);
}

#[test]
fn revoking_while_starting_fails_the_session() {
    let rig = rig_with(Options {
        open: false,
        ..Options::default()
    });
    let session = rig.start();
    rig.state
        .revoke_permissions(json!({ "contractId": rig.current_contract() }))
        .unwrap();
    assert_eq!(rig.session(&session.id).state, SessionState::Failed);
    assert!(!rig.folder(&session.id).exists());
}

#[test]
fn start_and_stop_refuse_what_does_not_match() {
    let rig = rig();
    let old = rig.current_contract();
    rig.contract();
    let with = |field: &str, value: Value| {
        let mut request = rig.request();
        request[field] = value;
        code(rig.state.start_session(request))
    };
    assert_eq!(with("agentId", json!("agt_other")), ErrorCode::NotFound);
    assert_eq!(with("contractId", json!("ctr_other")), ErrorCode::NotFound);
    assert_eq!(with("contractId", json!(old)), ErrorCode::ContractInvalid);
    assert_eq!(
        with("workspaceRoot", json!(rig.scratch.0)),
        ErrorCode::InvalidArgument
    );
    assert_eq!(with("extra", json!(1)), ErrorCode::InvalidArgument);
    assert_eq!(
        code(rig.state.stop_session(json!({ "sessionId": "ses_other" }))),
        ErrorCode::NotFound
    );
    assert!(rig.state.list_sessions().unwrap().is_empty());

    let elsewhere = rig_with(Options {
        supported: false,
        ..Options::default()
    });
    assert_eq!(
        code(elsewhere.state.start_session(elsewhere.request())),
        ErrorCode::UnsupportedPlatform
    );
}

#[test]
fn an_environment_start_keeps_its_simulated_session_and_cannot_launch_it() {
    let scratch = Scratch::new();
    let audit = Arc::new(AuditStore::in_memory(scratch.0.join("evidence")).unwrap());
    let state = AppState::new(Some(scratch.authorizer(30))).with_audit(audit);
    let listed = state.list_sessions().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].state, listed[0].provenance),
        (SessionState::Active, Provenance::Simulated)
    );
    let status = state.get_workspace().unwrap();
    assert_eq!(status.provenance, Provenance::Simulated);
    assert_eq!(
        status.workspace_root.unwrap(),
        scratch.workspace().to_str().unwrap()
    );
    let request = json!({ "agentId": common::AGENT_ID, "contractId": "ctr_1",
                          "workspaceRoot": scratch.workspace() });
    assert_eq!(
        code(state.start_session(request)),
        ErrorCode::ContractInvalid
    );
    assert_eq!(
        code(state.stop_session(json!({ "sessionId": listed[0].id }))),
        ErrorCode::SessionStateInvalid
    );
}

#[test]
fn without_a_folder_the_app_fails_closed() {
    let rig = bare(Options::default());
    assert_eq!(rig.state.get_workspace().unwrap().workspace_root, None);
    assert!(rig.state.list_sessions().unwrap().is_empty());
    for error in [
        rig.state.list_agents().unwrap_err(),
        rig.state.list_approvals(json!({})).unwrap_err(),
        rig.state.list_contracts(json!({})).unwrap_err(),
        rig.state
            .start_session(json!({ "agentId": "a", "contractId": "c", "workspaceRoot": "/" }))
            .unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::TransportUnavailable);
        assert_eq!(
            error.message,
            "Choose the folder Claude works in on the Sessions screen first."
        );
    }
    let no_log = AppState::new(None);
    assert_eq!(
        code(no_log.set_workspace(json!({ "workspaceRoot": rig.scratch.workspace() }))),
        ErrorCode::TransportUnavailable
    );
}

#[test]
fn replacing_workspace_invalidates_previously_confirmed_input() {
    let rig = rig();
    let old = rig.accept();
    let other = rig.scratch.0.join("other");
    fs::create_dir(&other).unwrap();
    rig.choose(&other).unwrap();
    assert_eq!(code(rig.state.create_contract(old)), ErrorCode::NotFound);
    assert!(
        rig.state.list_contracts(json!({})).unwrap()[0]
            .rules
            .is_empty()
    );
}

fn file_profile_rig() -> (Rig, sentinel_types::SecurityContract) {
    let rig = rig();
    let mut request = rig.accept();
    request["rules"][0] = json!({
        "effect":"allow", "actionKind":"file_read", "enabled":true,
        "resource":format!("{}/**", rig.scratch.workspace().display())
    });
    let contract = rig.state.create_contract(request).unwrap();
    (rig, contract)
}

#[test]
fn tightening_file_access_stops_the_old_profile() {
    let (rig, contract) = file_profile_rig();
    let (session, pid) = rig.running();
    rig.state
        .tighten_contract(json!({"contractId":contract.id, "attackIds":["read_env"]}))
        .unwrap();
    rig.reaches(&session.id, SessionState::Stopped);
    eventually("the agent is gone", || (!alive(&pid)).then_some(()));
}

#[test]
fn revoking_file_access_stops_the_old_profile() {
    let (rig, contract) = file_profile_rig();
    let (session, pid) = rig.running();
    rig.state
        .revoke_permissions(json!({"contractId":contract.id,"ruleIds":[contract.rules[0].id]}))
        .unwrap();
    rig.reaches(&session.id, SessionState::Stopped);
    eventually("the agent is gone", || (!alive(&pid)).then_some(()));
}

#[test]
fn a_chosen_folder_starts_with_nothing_allowed() {
    let rig = bare(Options::default());
    rig.choose(&rig.scratch.workspace()).unwrap();
    let status = rig.state.get_workspace().unwrap();
    assert_eq!(status.provenance, Provenance::Real);
    let contracts = rig.state.list_contracts(json!({})).unwrap();
    assert_eq!(contracts[0].name, "Nothing allowed yet");
    assert!(contracts[0].rules.is_empty());
    assert_eq!(contracts[0].provenance, Provenance::Real);
    assert!(rig.state.list_sessions().unwrap().is_empty());
    let token = fs::read_to_string(rig.scratch.0.join("run/hook.token")).unwrap();
    assert_eq!(rig.ask(&token, "ls"), Effect::Deny, "no token is good yet");
    // The drill judges the contract before any session.
    let drill = rig.state.run_safety_drill().unwrap();
    assert!(drill.results.iter().all(|r| r.effect == Effect::Deny));
    rig.contract();
    let events = rig.events();
    assert!(
        events.iter().all(|e| e.session_id.is_none()),
        "no session yet"
    );
}

#[test]
fn folders_the_agent_must_not_get_are_refused_and_nothing_changes() {
    let rig = bare(Options::default());
    let dir = rig.scratch.0.clone();
    fs::write(dir.join("file"), "x").unwrap();
    fs::create_dir(dir.join("data/sub")).unwrap();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap())
        .canonicalize()
        .unwrap();
    let mut refused = vec![
        PathBuf::from("/"),
        home.clone(),
        home.parent().unwrap().to_owned(),
        // Holds the data and runtime folders, or is one.
        dir.clone(),
        dir.join("data"),
        dir.join("data/sub"),
        dir.join("run"),
        // Holds the app, or the hook.
        Path::new(APP).parent().unwrap().to_owned(),
        dir.join("it's bin"),
        dir.join("file"),
        dir.join("missing"),
        PathBuf::from("relative"),
    ];
    // Settings and keys of other programs. Only the ones this computer has can be tried.
    refused.extend(
        [
            ".ssh",
            ".claude",
            ".config",
            ".cargo",
            "Library",
            "Library/Keychains",
        ]
        .map(|n| home.join(n))
        .into_iter()
        .filter(|p| p.is_dir()),
    );
    // macOS: other spellings of the same folders.
    let data_volume = Path::new("/System/Volumes/Data").join(home.strip_prefix("/").unwrap());
    let shouting = PathBuf::from(home.to_str().unwrap().to_uppercase());
    refused.extend([data_volume, shouting].into_iter().filter(|p| p.is_dir()));
    let check = || {
        for folder in &refused {
            assert_eq!(
                code(rig.choose(folder).map(|()| 0)),
                ErrorCode::InvalidArgument,
                "{}",
                folder.display()
            );
        }
    };
    check();
    assert_eq!(rig.state.get_workspace().unwrap().workspace_root, None);
    rig.choose(&rig.scratch.workspace()).unwrap();
    let before = rig.current_contract();
    check();
    assert_eq!(rig.current_contract(), before);
}

#[test]
fn a_server_that_cannot_start_leaves_things_as_they_were() {
    let rig = bare(Options::default());
    fs::write(rig.scratch.0.join("run/hook.sock"), "not ours").unwrap();
    assert_eq!(
        code(rig.choose(&rig.scratch.workspace()).map(|()| 0)),
        ErrorCode::Internal
    );
    assert_eq!(rig.state.get_workspace().unwrap().workspace_root, None);
}

type Got = Arc<Mutex<Vec<EventEnvelope>>>;

fn collect(state: &AppState, filter: Value) -> (u32, Got) {
    let got = Got::default();
    let into = Arc::clone(&got);
    let sink: Sink = Box::new(move |e| {
        into.lock().unwrap().push(e.clone());
        Ok(())
    });
    (state.subscribe_events(filter, sink).unwrap(), got)
}

fn states(got: &Got) -> Vec<SessionState> {
    let got = got.lock().unwrap();
    got.iter()
        .filter_map(|e| match e {
            EventEnvelope::SessionChanged(s) => Some(s.state),
            _ => None,
        })
        .collect()
}

#[test]
fn subscribers_get_the_changes_in_order_and_only_what_they_asked_for() {
    use SessionState::{Active, Starting, Stopped, Stopping};
    let rig = rig();
    let (_, all) = collect(&rig.state, json!({}));
    let (gone, after) = collect(&rig.state, json!({}));
    rig.state.unsubscribe_events(gone);
    let (_, decisions) = collect(&rig.state, json!({ "categories": ["decision"] }));
    let (_, other) = collect(&rig.state, json!({ "sessionId": "ses_other" }));
    let calls = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&calls);
    let broken: Sink = Box::new(move |_| {
        *counted.lock().unwrap() += 1;
        Err(())
    });
    rig.state.subscribe_events(json!({}), broken).unwrap();
    assert_eq!(
        code(
            rig.state
                .subscribe_events(json!({ "categories": ["x"] }), Box::new(|_| Ok(())))
        ),
        ErrorCode::InvalidArgument
    );

    let (session, _) = rig.running();
    rig.reaches(&session.id, Active);
    let (_, mine) = collect(&rig.state, json!({ "sessionId": session.id }));
    let token = rig.token();
    assert_eq!(rig.ask(&token, "ls"), Effect::Allow);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| rig.ask(&token, "git status"));
        let pending = wait_pending(&rig.state);
        rig.state
            .resolve_approval(json!({ "approvalId": pending.id, "resolution": "deny" }))
            .unwrap();
        assert_eq!(waiting.join().unwrap(), Effect::Deny);
    });
    rig.state
        .stop_session(json!({ "sessionId": session.id }))
        .unwrap();
    rig.reaches(&session.id, Stopped);
    eventually("delivery", || states(&all).contains(&Stopped).then_some(()));
    eventually("delivery", || {
        states(&mine).contains(&Stopped).then_some(())
    });

    assert_eq!(states(&all), [Starting, Active, Stopping, Stopped]);
    assert_eq!(states(&mine), [Stopping, Stopped]);
    let approvals: Vec<_> = all
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            EventEnvelope::ApprovalChanged(a) => Some(a.status),
            _ => None,
        })
        .collect();
    assert_eq!(approvals.len(), 2, "opened and ended");
    assert_eq!(approvals[1], sentinel_types::ApprovalStatus::Denied);
    // Every recorded event of the run was sent, in order.
    let sent: Vec<String> = all
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            EventEnvelope::SecurityEvent(e) => Some(e.id.clone()),
            _ => None,
        })
        .collect();
    let mut recorded: Vec<String> = rig.events().into_iter().map(|e| e.id).collect();
    recorded.sort();
    assert!(!sent.is_empty() && sent.iter().all(|id| recorded.contains(id)));
    assert!(sent.windows(2).all(|w| w[0] < w[1]), "{sent:?}");
    // Categories filter security events only.
    assert!(states(&decisions).contains(&Stopped));
    let filtered = decisions.lock().unwrap();
    let security = filtered.iter().filter_map(|e| match e {
        EventEnvelope::SecurityEvent(e) => Some(e.category),
        _ => None,
    });
    assert_eq!(security.collect::<Vec<_>>(), [EventCategory::Decision; 2]);
    assert!(other.lock().unwrap().is_empty());
    assert!(after.lock().unwrap().is_empty());
    assert_eq!(*calls.lock().unwrap(), 1, "removed after its first failure");
}

#[test]
fn a_slow_listener_does_not_delay_a_decision() {
    let rig = rig();
    let (session, _) = rig.running();
    rig.reaches(&session.id, SessionState::Active);
    let (release, held) = std::sync::mpsc::channel::<()>();
    let done = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&done);
    let slow: Sink = Box::new(move |_| {
        let _ = held.recv_timeout(Duration::from_secs(20));
        flag.store(true, Ordering::SeqCst);
        Ok(())
    });
    rig.state.subscribe_events(json!({}), slow).unwrap();
    let token = rig.token();
    for _ in 0..5 {
        assert_eq!(rig.ask(&token, "ls"), Effect::Allow);
    }
    // A second subscriber would wait behind it; the audit log does not.
    rig.audit.close_for_test();
    assert_eq!(rig.ask(&token, "ls"), Effect::Deny);
    assert!(!done.load(Ordering::SeqCst), "a decision waited for it");
    drop(release);
}

#[test]
fn a_session_never_starts_when_its_limits_do_not_hold() {
    let rig = rig_with(Options {
        real_limits: true,
        ..Options::default()
    });
    let session = rig.start();
    assert_eq!(session.state, SessionState::Failed);
    assert_eq!(session.enforcement_level, EnforcementStatus::Advisory);
    let error = session.error.unwrap();
    assert_eq!(error.code, ErrorCode::EnforcementUnavailable);
    assert!(error.message.contains("did not hold"), "{}", error.message);
    assert!(rig.seen.scripts.lock().unwrap().is_empty());
}

/// Starts a session with the default host: real limits, real proxy, real check. Only the agent is a stand-in.
#[cfg(target_os = "macos")]
fn real_session(agent: &'static str) -> (Rig, AppState, ProtectedSession, PathBuf) {
    let rig = bare(Options {
        agent,
        ..Options::default()
    });
    let real = Host::default();
    let bin = rig.scratch.0.join("it's bin");
    let (tx, scripts) = std::sync::mpsc::channel();
    let state = AppState::new(None)
        .with_audit(Arc::clone(&rig.audit))
        .with_host(Host {
            runtime_dir: Some(rig.scratch.0.join("run")),
            app: Some(APP.into()),
            hook: Some(bin.join("sentinel-hook")),
            claude: Some(bin.join("claude")),
            open: Box::new(move |script| tx.send(script.to_owned()).map_err(std::io::Error::other)),
            ..real
        });
    let ws = rig.scratch.workspace();
    state.set_workspace(json!({ "workspaceRoot": ws })).unwrap();
    let agent = state.list_agents().unwrap()[0].id.clone();
    let contract = state.list_contracts(json!({})).unwrap()[0].id.clone();
    let session = state
        .start_session(json!({ "agentId": agent, "contractId": contract, "workspaceRoot": ws }))
        .unwrap();
    assert_eq!(session.error, None);
    assert_eq!(session.state, SessionState::Starting);
    assert_eq!(session.enforcement_level, EnforcementStatus::Enforced);
    let script = scripts.recv().unwrap();
    (rig, state, session, script)
}

/// Stop and revoke end what the agent left running, even a program that detached from it completely.
#[cfg(target_os = "macos")]
#[test]
fn a_detached_program_ends_with_the_session() {
    // Named after this run, so another one on this computer is not mistaken for it.
    let time = format!("617.{}", std::process::id());
    let detach = format!(
        r#"/usr/bin/perl -MPOSIX -e 'fork and exit; POSIX::setsid(); fork and exit; exec "/bin/sleep", "{time}"'"#
    );
    let sleeping = || {
        let out = Command::new("/usr/bin/pgrep")
            .args(["-f", &format!("^/bin/sleep {time}$")])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    // Outside the limits: must be left alone.
    let mut bystander = Command::new("/bin/sleep")
        .arg("60")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    for how in ["stop", "revoke", "quit", "agent exits"] {
        let agent = if how == "agent exits" {
            Box::leak(format!("{detach}\n/bin/sleep 5").into_boxed_str())
        } else {
            Box::leak(format!("{detach}\nexec /bin/sleep 30").into_boxed_str())
        };
        let (_rig, state, session, script) = real_session(agent);
        let mut launcher = Command::new(script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = eventually("it runs", || Some(sleeping()).filter(|p| !p.is_empty()));
        assert!(alive(&pid));
        match how {
            "stop" => drop(
                state
                    .stop_session(json!({ "sessionId": session.id }))
                    .unwrap(),
            ),
            "revoke" => drop(
                state
                    .revoke_permissions(json!({ "contractId": session.contract_id }))
                    .unwrap(),
            ),
            "quit" => state.shutdown(),
            _ => {}
        }
        eventually("the session ended", || {
            (state.list_sessions().unwrap()[0].state == SessionState::Stopped).then_some(())
        });
        assert_eq!(sleeping(), "", "left running after {how}");
        assert!(launcher.wait().unwrap().success());
        state.shutdown();
    }
    assert!(bystander.try_wait().unwrap().is_none());
    bystander.kill().unwrap();
    bystander.wait().unwrap();
}

/// Quitting the app is not a kill: Claude puts the Terminal back in order first.
#[cfg(target_os = "macos")]
#[test]
fn quitting_lets_the_agent_close_itself() {
    let (_rig, state, _, script) = real_session(
        "trap 'echo closed itself; exit 0' TERM\necho running\nwhile :; do /bin/sleep 0.1; done",
    );
    let mut launcher = Command::new(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(launcher.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok);
    assert!(lines.any(|l| l == "running"));
    state.shutdown();
    let stopped = state.list_sessions().unwrap()[0].clone();
    assert_eq!(
        (stopped.state, stopped.error),
        (SessionState::Stopped, None)
    );
    assert!(lines.any(|l| l == "closed itself"));
    assert!(launcher.wait().unwrap().success());
}

#[cfg(target_os = "macos")]
#[test]
fn with_the_real_limits_a_session_is_enforced() {
    let (rig, state, _, script) = real_session("exec sleep 1");
    let ws = rig.scratch.workspace();
    // The stand-in writes to the folder first thing, which this contract does not allow.
    let out = Command::new(script).output().unwrap();
    assert!(!ws.join("env.txt").exists() && !ws.join("env.part").exists());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not permitted"));
    let ended = eventually("it ended", || {
        let s = state.list_sessions().unwrap()[0].clone();
        (s.state == SessionState::Stopped).then_some(s)
    });
    assert_eq!(ended.enforcement_level, EnforcementStatus::Enforced);
    state.shutdown();
}
