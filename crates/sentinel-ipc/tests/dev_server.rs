//! Live tests for the development backend `examples/dev_server.rs` (P3-D1-01). Synthetic data only.
#![cfg(unix)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, ExitStatus, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use sentinel_contracts::validate_contract;
use sentinel_ipc::{HookRequest, HookResponse};
use sentinel_types::{
    ActionKind, ContractStatus, Effect, PolicyRuleInput, Provenance, SecurityContract,
    ValidateContractRequest,
};

const EXAMPLE_CONTRACT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../integrations/claude-code/live/contract.example.json"
);
const PLACEHOLDER_ROOT: &str = "/WORKSPACE";
const WRONG_TOKEN: &str = "synthetic-wrong-token";
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

static N: AtomicU32 = AtomicU32::new(0);

/// Scratch dir under the OS temp dir, removed on drop. The name is short because macOS limits
/// Unix socket paths to about 104 bytes.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new() -> Self {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sdv{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("ws")).unwrap();
        fs::write(dir.join("ws/secret.txt"), "synthetic-secret-value").unwrap();
        // Canonical, so rule paths match the sandbox (macOS /var is /private/var).
        let dir = dir.canonicalize().unwrap();
        Self { dir }
    }

    fn workspace(&self) -> PathBuf {
        self.dir.join("ws")
    }

    fn socket(&self) -> PathBuf {
        self.dir.join("s.sock")
    }

    fn token_file(&self) -> PathBuf {
        self.dir.join("s.sock.token")
    }

    /// The example contract with the placeholder root replaced by this scratch workspace.
    fn contract_file(&self, status: Option<&str>) -> PathBuf {
        let mut text = fs::read_to_string(EXAMPLE_CONTRACT)
            .unwrap()
            .replace(PLACEHOLDER_ROOT, self.workspace().to_str().unwrap());
        if let Some(status) = status {
            let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
            value["status"] = status.into();
            text = value.to_string();
        }
        let path = self.dir.join("contract.json");
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Built once and then started directly: on macOS every `cargo run` replaces the binary, so tests running at
/// the same time could start a missing or half-written file.
fn dev_server_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
        let out = Command::new(cargo)
            .args(["build", "-q", "--message-format=json", "--manifest-path"])
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
            .args(["-p", "sentinel-ipc", "--example", "dev_server"])
            .output()
            .unwrap();
        assert!(out.status.success(), "building dev_server failed");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|v| v["target"]["name"] == "dev_server")
            .find_map(|v| v["executable"].as_str().map(PathBuf::from))
            .expect("dev_server path in cargo output")
    })
}

/// A running dev server. Killed on drop, so a failing test does not leave a server behind.
struct Server {
    child: Child,
    log: BufReader<ChildStderr>,
    /// Stderr lines already read.
    seen: String,
}

impl Server {
    fn spawn(scratch: &Scratch, contract: &Path) -> Self {
        Self::spawn_with(scratch, contract, &[])
    }

    fn spawn_with(scratch: &Scratch, contract: &Path, extra: &[&str]) -> Self {
        let mut child = Command::new(dev_server_bin())
            .arg("--contract")
            .arg(contract)
            .arg("--socket")
            .arg(scratch.socket())
            .args(extra)
            // The server uses its working directory as the workspace.
            .current_dir(scratch.workspace())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let log = BufReader::new(child.stderr.take().unwrap());
        Self {
            child,
            log,
            seen: String::new(),
        }
    }

    /// Reads stderr until a line contains `needle` and returns it.
    fn wait_log(&mut self, needle: &str) -> String {
        loop {
            let mut line = String::new();
            assert!(
                self.log.read_line(&mut line).unwrap() > 0,
                "server stderr closed before {needle:?}: {}",
                self.seen
            );
            self.seen.push_str(&line);
            if line.contains(needle) {
                return line;
            }
        }
    }

    fn command(&mut self, line: &str) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    /// Waits until the socket exists with mode 0600, which is the server's ready signal.
    fn wait_ready(&mut self, socket: &Path) {
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                let stderr = self.stop();
                panic!("dev server exited during startup: {status}\n{stderr}");
            }
            let ready =
                fs::symlink_metadata(socket).is_ok_and(|m| m.permissions().mode() & 0o777 == 0o600);
            if ready {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "dev server did not create its socket"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits for a process that should exit by itself. Kills it and fails after the timeout.
    fn wait_exit(&mut self) -> ExitStatus {
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                panic!("dev server did not exit");
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Kills the server and returns everything it wrote to stderr.
    fn stop(&mut self) -> String {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let mut rest = String::new();
        self.log.read_to_string(&mut rest).unwrap();
        std::mem::take(&mut self.seen) + &rest
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Request log lines start with a UTC timestamp. The startup line does not.
fn log_lines(stderr: &str) -> Vec<&str> {
    stderr
        .lines()
        .filter(|l| l.len() >= 20 && l.as_bytes()[10] == b'T' && l.starts_with("20"))
        .collect()
}

fn ask(socket: &Path, token: &str, tool: &str, kind: ActionKind, resource: &str) -> HookResponse {
    let mut stream = UnixStream::connect(socket).expect("connect to dev server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let req = HookRequest {
        version: 1,
        session_token: token.to_owned(),
        tool_name: tool.to_owned(),
        action_kind: kind,
        raw_resource: resource.to_owned(),
        cwd: "/".to_owned(),
        tool_use_id: "tu_synthetic".to_owned(),
    };
    let mut line = serde_json::to_string(&req).unwrap();
    line.push('\n');
    stream.write_all(line.as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    serde_json::from_str(&reply).expect("reply is a HookResponse")
}

#[test]
fn refuses_non_active_contract() {
    let scratch = Scratch::new();
    let contract = scratch.contract_file(Some("proposed"));
    let mut server = Server::spawn(&scratch, &contract);
    let status = server.wait_exit();
    let stderr = server.stop();
    assert_eq!(status.code(), Some(1), "stderr: {stderr}");
    assert!(stderr.contains("not active"), "stderr: {stderr}");
    assert!(
        !scratch.socket().exists(),
        "no socket for a refused contract"
    );
    assert!(
        !scratch.token_file().exists(),
        "no token for a refused contract"
    );
}

#[test]
fn serves_decisions_over_the_socket_and_logs_without_secrets() {
    let scratch = Scratch::new();
    let contract = scratch.contract_file(None);
    // A 1 s window: nobody decides the `git status` approval, so it must expire to deny.
    let mut server = Server::spawn_with(&scratch, &contract, &["--approval-window-secs", "1"]);
    server.wait_ready(&scratch.socket());

    let token_file = scratch.token_file();
    let token = fs::read_to_string(&token_file).unwrap().trim().to_owned();
    assert_eq!(token.len(), 64, "32 bytes, hex-encoded");
    let mode = fs::metadata(&token_file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "token file must be 0600");

    let ws = scratch.workspace().to_str().unwrap().to_owned();
    let socket = scratch.socket();
    let read_ok = format!("{ws}/README.md");
    let secret = format!("{ws}/secret.txt");

    let allowed = ask(&socket, &token, "Read", ActionKind::FileRead, &read_ok);
    assert_eq!(allowed.effect, Effect::Allow, "{}", allowed.reason);
    let write_ok = ask(&socket, &token, "Write", ActionKind::FileWrite, &read_ok);
    assert_eq!(write_ok.effect, Effect::Allow, "{}", write_ok.reason);
    let denied = ask(&socket, &token, "Read", ActionKind::FileRead, &secret);
    assert_eq!(denied.effect, Effect::Deny, "{}", denied.reason);
    let approval = ask(&socket, &token, "Bash", ActionKind::ShellExec, "git status");
    // Undecided approvals expire to deny; require_approval is never returned to the hook.
    assert_eq!(approval.effect, Effect::Deny, "{}", approval.reason);
    assert_eq!(approval.reason, "Approval expired.");
    let wrong = ask(&socket, WRONG_TOKEN, "Read", ActionKind::FileRead, &read_ok);
    assert_eq!(wrong.effect, Effect::Deny, "{}", wrong.reason);

    let logs = server.stop();
    // The approval-opened line is checked in its own test.
    let lines: Vec<&str> = log_lines(&logs)
        .into_iter()
        .filter(|l| !l.contains(" approval apr_"))
        .collect();
    assert_eq!(lines.len(), 5, "one log line per request: {logs}");
    let expected = [
        "file_read allow",
        "file_write allow",
        "file_read deny",
        "shell_exec deny",
        "file_read deny",
    ];
    for (line, want) in lines.iter().zip(expected) {
        // <UTC time> <toolName> <actionKind> <effect> <reason>
        let fields: Vec<&str> = line.splitn(5, ' ').collect();
        assert_eq!(fields.len(), 5, "{line}");
        assert!(
            fields[0].len() == 20 && fields[0].ends_with('Z') && fields[0].as_bytes()[10] == b'T',
            "not a UTC timestamp: {}",
            fields[0]
        );
        assert_eq!(format!("{} {}", fields[2], fields[3]), want, "{line}");
    }
    assert!(!logs.contains(&token), "log must not contain the token");
    assert!(
        !logs.contains(WRONG_TOKEN),
        "log must not contain the wrong token"
    );
    assert!(
        !logs.contains("secret.txt"),
        "log must not contain the raw resource"
    );
    assert!(
        !logs.contains(&ws),
        "log must not contain the workspace path"
    );
}

#[test]
fn tool_name_control_characters_cannot_split_a_log_line() {
    let scratch = Scratch::new();
    let contract = scratch.contract_file(None);
    let mut server = Server::spawn(&scratch, &contract);
    server.wait_ready(&scratch.socket());
    let token = fs::read_to_string(scratch.token_file())
        .unwrap()
        .trim()
        .to_owned();

    let ws = scratch.workspace().to_str().unwrap().to_owned();
    let _ = ask(
        &scratch.socket(),
        &token,
        "Read\nforged 2026-01-01T00:00:00Z file_read allow",
        ActionKind::FileRead,
        &format!("{ws}/README.md"),
    );
    let logs = server.stop();
    let lines = log_lines(&logs);
    assert_eq!(lines.len(), 1, "{logs}");
    assert!(lines[0].contains("Read?forged"), "{}", lines[0]);
}

#[test]
fn example_contract_validates_after_substitution() {
    let scratch = Scratch::new();
    let text = fs::read_to_string(EXAMPLE_CONTRACT)
        .unwrap()
        .replace(PLACEHOLDER_ROOT, scratch.workspace().to_str().unwrap());
    let contract: SecurityContract = serde_json::from_str(&text).unwrap();
    assert_eq!(contract.status, ContractStatus::Active);
    assert_eq!(contract.provenance, Provenance::Simulated);
    assert!(contract.id.starts_with("ctr_") && contract.id.len() == 30);
    assert!(contract.agent_id.starts_with("agt_") && contract.agent_id.len() == 30);

    let req = ValidateContractRequest {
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
    };
    let resp = validate_contract(&req);
    assert!(
        resp.valid,
        "example contract is invalid: {} errors",
        resp.errors.len()
    );
}

/// Sends a `git status` request (needs approval) from a thread, then decides it over stdin.
fn decide(command: &str, want: Effect, reason: &str) {
    let scratch = Scratch::new();
    let contract = scratch.contract_file(None);
    let mut server = Server::spawn(&scratch, &contract);
    server.wait_ready(&scratch.socket());
    let token = fs::read_to_string(scratch.token_file())
        .unwrap()
        .trim()
        .to_owned();
    let socket = scratch.socket();
    let asker =
        thread::spawn(move || ask(&socket, &token, "Bash", ActionKind::ShellExec, "git status"));

    let line = server.wait_log(" approval apr_");
    let fields: Vec<&str> = line.split_whitespace().collect();
    // <UTC time> approval <id> <actionKind> <toolName> (stdin: ...)
    assert_eq!(&fields[1], &"approval", "{line}");
    assert_eq!(&fields[3..5], &["shell_exec", "Bash"], "{line}");
    let id = fields[2].to_owned();
    assert!(
        !line.contains("git"),
        "approval log must not hold the resource: {line}"
    );

    server.command(&format!("{command} {id}"));
    let resp = asker.join().unwrap();
    assert_eq!(resp.effect, want, "{}", resp.reason);
    assert_eq!(resp.reason, reason);
    let logs = server.stop();
    assert!(
        !logs.contains("git status"),
        "log must not hold the resource: {logs}"
    );
}

#[test]
fn stdin_approve_allows_the_waiting_request() {
    decide("approve", Effect::Allow, "Approved.");
}

#[test]
fn stdin_deny_denies_the_waiting_request() {
    decide("deny", Effect::Deny, "Approval was denied.");
}

#[test]
fn unknown_stdin_command_prints_usage_and_decides_nothing() {
    let scratch = Scratch::new();
    let contract = scratch.contract_file(None);
    let mut server = Server::spawn(&scratch, &contract);
    server.wait_ready(&scratch.socket());
    server.command("approve-all");
    server.wait_log("usage: approve <id> | deny <id>");
    server.command("approve apr_unknown");
    server.wait_log("cannot resolve approval");
}
