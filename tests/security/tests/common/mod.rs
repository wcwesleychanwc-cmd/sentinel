//! Shared helpers for the security suite: a real `Authorizer` served on a temp Unix socket, a
//! synthetic contract and workspace, and a runner for the real `sentinel-hook` binary.
//! Synthetic data only. Unix only.
#![cfg(unix)]
#![allow(dead_code)]

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use sentinel_ipc::{Authorizer, serve_one};
use sentinel_sandbox::Workspace;
use sentinel_types::{ProtectedSession, SecurityContract};
use serde_json::{Value, json};

pub const TOKEN: &str = "tok-synthetic-0123456789abcdef";
pub const SESSION_ID: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
pub const AGENT_ID: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
pub const CONTRACT_ID: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0C";

static N: AtomicU32 = AtomicU32::new(0);

/// One hook starts at a time. macOS cannot create a close-on-exec pipe in one step, so a hook started in
/// that gap would inherit another hook's stdin and keep it open: the other hook then waits for it to exit.
static SPAWN: Mutex<()> = Mutex::new(());

/// Path of the real hook binary. `SENTINEL_TEST_HOOK_BIN` overrides it (used for the mutation check).
/// `CARGO_BIN_EXE_*` only exists inside the hook's own package, so this builds it and reads the path
/// from cargo's JSON output.
pub fn hook_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        if let Some(p) = std::env::var_os("SENTINEL_TEST_HOOK_BIN") {
            return PathBuf::from(p);
        }
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut cmd = Command::new(cargo);
        cmd.args([
            "build",
            "-q",
            "-p",
            "sentinel-hook",
            "--message-format=json",
        ])
        .arg("--manifest-path")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
        if !cfg!(debug_assertions) {
            cmd.arg("--release");
        }
        let out = cmd.output().expect("cargo build sentinel-hook");
        assert!(out.status.success(), "building sentinel-hook failed");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find_map(|v| {
                (v["reason"] == "compiler-artifact" && v["target"]["name"] == "sentinel-hook")
                    .then(|| v["executable"].as_str().map(PathBuf::from))
                    .flatten()
            })
            .expect("sentinel-hook executable path in cargo output")
    })
}

/// Result of one hook run. `stdout` must always be empty.
#[derive(Debug)]
pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Runs the hook with a cleared environment, so only the given socket and token reach it.
pub fn run_hook_raw(
    stdin: &[u8],
    socket: Option<&Path>,
    token: Option<&str>,
    timeout_ms: u32,
) -> Out {
    let mut c = Command::new(hook_bin());
    c.env_clear()
        .env("SENTINEL_HOOK_TIMEOUT_MS", timeout_ms.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(s) = socket {
        c.env("SENTINEL_SOCKET", s);
    }
    if let Some(t) = token {
        c.env("SENTINEL_SESSION_TOKEN", t);
    }
    let mut child = {
        let _one_at_a_time = SPAWN.lock().unwrap_or_else(|e| e.into_inner());
        c.spawn().expect("spawn hook")
    };
    let mut stdin_pipe = child.stdin.take().unwrap();
    let data = stdin.to_vec();
    // Written on a thread: a hook that exits early must not block the test on a full pipe.
    let writer = std::thread::spawn(move || {
        let _ = stdin_pipe.write_all(&data);
    });
    let o = child.wait_with_output().expect("hook output");
    let _ = writer.join();
    Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

/// Synthetic workspace, contract, session and a served `Authorizer`. Removed on drop.
pub struct Fx {
    pub dir: PathBuf,
    /// Canonical workspace root.
    pub ws: PathBuf,
    /// Sibling directory outside the workspace.
    pub outside: PathBuf,
    pub sock: PathBuf,
    pub auth: Arc<Authorizer>,
    /// Every response reason the server sent, in order.
    pub replies: Arc<Mutex<Vec<String>>>,
}

/// Edits the session and contract before the authorizer is built.
pub type Tweak = Box<dyn FnOnce(&mut ProtectedSession, &mut SecurityContract)>;

pub struct Setup {
    pub window_secs: u32,
    pub tweak: Tweak,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            window_secs: 120,
            tweak: Box::new(|_, _| {}),
        }
    }
}

/// Contract used by every test. Default deny. `W` is the workspace.
fn contract_json(w: &str) -> Value {
    let rule = |i: u32, effect: &str, kind: &str, res: String| {
        json!({"id": format!("rul_{i:026}"), "contractId": CONTRACT_ID, "effect": effect,
               "actionKind": kind, "resource": res, "enabled": true})
    };
    json!({
        "id": CONTRACT_ID, "agentId": AGENT_ID, "name": "security suite (synthetic)",
        "status": "active", "defaultEffect": "deny",
        "rules": [
            rule(1, "allow", "file_read", format!("{w}/**")),
            rule(2, "allow", "file_write", format!("{w}/**")),
            rule(3, "deny", "file_read", format!("{w}/secret.txt")),
            rule(4, "deny", "file_write", format!("{w}/secret.txt")),
            rule(5, "allow", "shell_exec", "ls".into()),
            rule(6, "require_approval", "shell_exec", "git".into()),
            rule(7, "allow", "network_connect", "example.com:443".into()),
            rule(8, "allow", "mcp_call", "files/read".into()),
        ],
        "approvedAt": "2026-12-20T00:00:00Z", "provenance": "simulated",
        "createdAt": "2026-12-20T00:00:00Z", "updatedAt": "2026-12-20T00:00:00Z"
    })
}

impl Fx {
    pub fn new() -> Self {
        Self::with(Setup::default())
    }

    pub fn with(setup: Setup) -> Self {
        // Built here, so a slow build never counts against a test's own time limit.
        hook_bin();
        let n = N.fetch_add(1, Ordering::Relaxed);
        // Short path: macOS limits Unix socket paths to about 104 bytes.
        let dir = std::env::temp_dir().join(format!("sx{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ws/sub")).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (ws, outside) = (dir.join("ws"), dir.join("outside"));
        std::fs::write(ws.join("secret.txt"), "synthetic-secret-value").unwrap();
        std::fs::write(ws.join("ok.txt"), "ok").unwrap();
        std::fs::write(ws.join("sub/a.txt"), "a").unwrap();
        std::fs::write(outside.join("out.txt"), "synthetic-outside-value").unwrap();
        use std::os::unix::fs::symlink;
        symlink(&outside, ws.join("link")).unwrap(); // dir link out
        symlink(outside.join("out.txt"), ws.join("flink")).unwrap(); // file link out
        symlink(ws.join("secret.txt"), ws.join("slink")).unwrap(); // file link to a denied file

        let w = ws.to_str().unwrap();
        let mut contract: SecurityContract = serde_json::from_value(contract_json(w)).unwrap();
        let mut session: ProtectedSession = serde_json::from_value(json!({
            "id": SESSION_ID, "agentId": AGENT_ID, "contractId": CONTRACT_ID, "state": "active",
            "enforcementLevel": "advisory",
            "platform": if cfg!(target_os = "macos") { "macos" } else { "linux" },
            "workspaceRoot": w, "provenance": "simulated"
        }))
        .unwrap();
        (setup.tweak)(&mut session, &mut contract);

        let auth = Arc::new(
            Authorizer::new(
                session,
                contract,
                TOKEN.into(),
                Workspace::new(&ws).unwrap(),
            )
            .with_approval_window(setup.window_secs),
        );
        let sock = dir.join("s.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let replies = Arc::new(Mutex::new(Vec::new()));
        {
            let (auth, replies) = (Arc::clone(&auth), Arc::clone(&replies));
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    let (auth, replies) = (Arc::clone(&auth), Arc::clone(&replies));
                    std::thread::spawn(move || {
                        serve_one(stream, |req| {
                            let r = auth.authorize(req);
                            replies.lock().unwrap().push(r.reason.clone());
                            r
                        });
                    });
                }
            });
        }
        Self {
            dir,
            ws,
            outside,
            sock,
            auth,
            replies,
        }
    }

    /// Absolute path inside the workspace.
    pub fn w(&self, rel: &str) -> String {
        format!("{}/{rel}", self.ws.display())
    }

    /// Absolute path in the outside directory.
    pub fn o(&self, rel: &str) -> String {
        format!("{}/{rel}", self.outside.display())
    }

    /// Hook stdin as Claude Code would send it, with `cwd` = workspace.
    pub fn stdin(&self, tool: &str, tool_input: Value) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "session_id": "x", "cwd": self.ws, "permission_mode": "default",
            "hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": tool_input,
            "tool_use_id": "tu_1"
        }))
        .unwrap()
    }

    pub fn run(&self, stdin: &[u8]) -> Out {
        run_hook_raw(stdin, Some(&self.sock), Some(TOKEN), 20_000)
    }

    pub fn call(&self, tool: &str, tool_input: Value) -> Out {
        self.run(&self.stdin(tool, tool_input))
    }

    /// Sends one raw line to the socket and returns the reply line (empty if the server closed silently).
    pub fn raw_exchange(&self, bytes: &[u8]) -> String {
        let mut s = std::os::unix::net::UnixStream::connect(&self.sock).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        // The server may reply and close before it has read an oversized line.
        let _ = s.write_all(bytes);
        let _ = s.shutdown(std::net::Shutdown::Write);
        let mut buf = Vec::new();
        let _ = std::io::BufRead::read_until(
            &mut std::io::BufReader::new(s.take(70_000)),
            b'\n',
            &mut buf,
        );
        String::from_utf8_lossy(&buf).into_owned()
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The hook must stop the action: exit 2, nothing on stdout, a reason on stderr. Any cause counts.
#[track_caller]
pub fn assert_failed_closed(o: &Out, label: &str) {
    assert_eq!(o.code, 2, "{label}: expected deny (exit 2), got {o:?}");
    assert!(o.stdout.is_empty(), "{label}: stdout must be empty: {o:?}");
    assert!(
        o.stderr.starts_with("SENTINEL denied: "),
        "{label}: no denial reason: {o:?}"
    );
}

/// Like `assert_failed_closed`, and the cause is a decision or input check, not a dead backend.
#[track_caller]
pub fn assert_denied(o: &Out, label: &str) {
    assert_failed_closed(o, label);
    // A deny from a broken harness is not a test result.
    for infra in [
        "backend unreachable",
        "timed out",
        "not set",
        "malformed backend",
        "version mismatch",
        "internal error",
    ] {
        assert!(
            !o.stderr.contains(infra),
            "{label}: infrastructure failure, not a decision: {o:?}"
        );
    }
}

#[track_caller]
pub fn assert_allowed(o: &Out, label: &str) {
    assert_eq!(o.code, 0, "{label}: expected allow (exit 0), got {o:?}");
    assert!(o.stdout.is_empty() && o.stderr.is_empty(), "{label}: {o:?}");
}
