//! Runs the built hook binary against a test server on a temp Unix socket. Synthetic fixtures only.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use sentinel_ipc::{Authorizer, HookRequest, HookResponse, serve_one};
use sentinel_types::*;

const TOKEN: &str = "tok-synthetic";
const SESSION: &str = "ses_01J9Z3K8V0XQ7T5R2M4N6P8S0A";
const AGENT: &str = "agt_01J9Z3K8V0XQ7T5R2M4N6P8S0B";
const CONTRACT: &str = "ctr_01J9Z3K8V0XQ7T5R2M4N6P8S0C";

static N: AtomicU32 = AtomicU32::new(0);

fn sock_path() -> PathBuf {
    let n = N.fetch_add(1, Ordering::Relaxed);
    // Short path: Unix socket paths are limited to about 100 bytes.
    PathBuf::from(format!("/tmp/sh{}-{n}.sock", std::process::id()))
}

/// Serves `conns` connections with `handler(stream)`, then exits.
fn server(handler: impl Fn(std::os::unix::net::UnixStream) + Send + 'static) -> PathBuf {
    let path = sock_path();
    let _ = std::fs::remove_file(&path);
    let l = UnixListener::bind(&path).unwrap();
    std::thread::spawn(move || {
        for s in l.incoming().take(1) {
            handler(s.unwrap());
        }
    });
    path
}

fn reply(effect: &str, version: u32) -> impl Fn(std::os::unix::net::UnixStream) + Send + 'static {
    let body = format!(r#"{{"version":{version},"effect":"{effect}","reason":"fixed reason"}}"#);
    move |mut s| {
        let mut l = String::new();
        BufReader::new(s.try_clone().unwrap())
            .read_line(&mut l)
            .unwrap();
        writeln!(s, "{body}").unwrap();
    }
}

fn raw_reply(bytes: Vec<u8>) -> impl Fn(std::os::unix::net::UnixStream) + Send + 'static {
    move |mut s| {
        let mut l = String::new();
        BufReader::new(s.try_clone().unwrap())
            .read_line(&mut l)
            .unwrap();
        let _ = s.write_all(&bytes);
    }
}

fn input(tool: &str, tool_input: &str) -> String {
    format!(
        r#"{{"session_id":"x","cwd":"/tmp","permission_mode":"default","hook_event_name":"PreToolUse","tool_name":"{tool}","tool_input":{tool_input},"tool_use_id":"tu_1","extra_unknown":1}}"#
    )
}

struct Out {
    code: i32,
    stderr: String,
    elapsed: Duration,
}

fn run_hook(
    stdin: &str,
    socket: Option<&PathBuf>,
    token: Option<&str>,
    timeout_ms: Option<&str>,
) -> Out {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sentinel-hook"));
    c.env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(s) = socket {
        c.env("SENTINEL_SOCKET", s);
    }
    if let Some(t) = token {
        c.env("SENTINEL_SESSION_TOKEN", t);
    }
    if let Some(t) = timeout_ms {
        c.env("SENTINEL_HOOK_TIMEOUT_MS", t);
    }
    let start = Instant::now();
    let mut child = c.spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes()); // hook may exit before reading it all
    let o = child.wait_with_output().unwrap();
    assert!(o.stdout.is_empty(), "hook must never write stdout");
    Out {
        code: o.status.code().unwrap_or(-1),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        elapsed: start.elapsed(),
    }
}

const READ: &str = r#"{"file_path":"/tmp/x"}"#;

#[test]
fn backend_allow_exits_0_silently() {
    let p = server(reply("allow", 1));
    let o = run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None);
    assert_eq!(o.code, 0);
    assert!(o.stderr.is_empty());
}

#[test]
fn backend_deny_exits_2_with_reason() {
    let p = server(reply("deny", 1));
    let o = run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None);
    assert_eq!(o.code, 2);
    assert!(o.stderr.contains("fixed reason"));
}

#[test]
fn backend_require_approval_exits_2() {
    let p = server(reply("require_approval", 1));
    let o = run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None);
    assert_eq!(o.code, 2);
    assert!(o.stderr.contains("unexpected approval reply"));
}

#[test]
fn missing_socket_env_exits_2() {
    assert_eq!(
        run_hook(&input("Read", READ), None, Some(TOKEN), None).code,
        2
    );
}

#[test]
fn missing_token_env_exits_2() {
    let p = server(reply("allow", 1));
    assert_eq!(run_hook(&input("Read", READ), Some(&p), None, None).code, 2);
}

#[test]
fn no_listener_exits_2() {
    let p = sock_path();
    assert_eq!(
        run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None).code,
        2
    );
}

#[test]
fn silent_server_times_out_with_exit_2() {
    let p = server(|s| {
        std::thread::sleep(Duration::from_secs(10));
        drop(s);
    });
    let o = run_hook(&input("Read", READ), Some(&p), Some(TOKEN), Some("300"));
    assert_eq!(o.code, 2);
    assert!(o.stderr.contains("timed out"), "{}", o.stderr);
    assert!(o.elapsed < Duration::from_secs(8), "{:?}", o.elapsed);
}

#[test]
fn garbage_response_exits_2() {
    let p = server(raw_reply(b"not json\n".to_vec()));
    assert_eq!(
        run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None).code,
        2
    );
}

#[test]
fn response_without_newline_exits_2() {
    let p = server(raw_reply(
        br#"{"version":1,"effect":"allow","reason":"r"}"#.to_vec(),
    ));
    assert_eq!(
        run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None).code,
        2
    );
}

#[test]
fn oversized_response_exits_2() {
    let mut big = format!(
        r#"{{"version":1,"effect":"allow","reason":"{}"}}"#,
        "a".repeat(70 * 1024)
    )
    .into_bytes();
    big.push(b'\n');
    let p = server(raw_reply(big));
    assert_eq!(
        run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None).code,
        2
    );
}

#[test]
fn wrong_version_exits_2() {
    let p = server(reply("allow", 2));
    assert_eq!(
        run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None).code,
        2
    );
}

#[test]
fn unknown_effect_exits_2() {
    let p = server(reply("maybe", 1));
    assert_eq!(
        run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None).code,
        2
    );
}

#[test]
fn unknown_response_field_exits_2() {
    let p = server(raw_reply(
        b"{\"version\":1,\"effect\":\"allow\",\"reason\":\"r\",\"x\":1}\n".to_vec(),
    ));
    assert_eq!(
        run_hook(&input("Read", READ), Some(&p), Some(TOKEN), None).code,
        2
    );
}

#[test]
fn malformed_stdin_exits_2() {
    let p = server(reply("allow", 1));
    assert_eq!(run_hook("{not json", Some(&p), Some(TOKEN), None).code, 2);
    assert_eq!(
        run_hook(r#"{"tool_name":"Read"}"#, Some(&p), Some(TOKEN), None).code,
        2
    );
}

#[test]
fn oversized_stdin_exits_2() {
    let p = server(reply("allow", 1));
    let big = input(
        "Bash",
        &format!(r#"{{"command":"{}"}}"#, "a".repeat(1100 * 1024)),
    );
    assert_eq!(run_hook(&big, Some(&p), Some(TOKEN), None).code, 2);
}

#[test]
fn unmapped_tool_exits_2_even_if_backend_would_allow() {
    let p = server(reply("allow", 1));
    let o = run_hook(
        &input("WebSearch", r#"{"query":"q"}"#),
        Some(&p),
        Some(TOKEN),
        None,
    );
    assert_eq!(o.code, 2);
}

#[test]
fn remote_agent_exits_2() {
    let o = run_hook(
        &input("Agent", r#"{"isolation":"remote"}"#),
        None,
        None,
        None,
    );
    assert_eq!(o.code, 2);
    assert!(o.stderr.contains("isolation"));
}

#[test]
fn no_side_effect_tool_exits_0_without_backend() {
    for tool in ["TodoWrite", "ToolSearch"] {
        assert_eq!(run_hook(&input(tool, "{}"), None, None, None).code, 0);
    }
}

// ---- end to end through Authorizer + evaluate ----

fn authorizer(ws: &str) -> Authorizer {
    let rule = |id: &str, effect, kind, res: &str| PolicyRule {
        id: id.into(),
        contract_id: CONTRACT.into(),
        effect,
        action_kind: kind,
        resource: res.into(),
        description: None,
        enabled: true,
    };
    let session = ProtectedSession {
        id: SESSION.into(),
        agent_id: AGENT.into(),
        contract_id: CONTRACT.into(),
        state: SessionState::Active,
        enforcement_level: EnforcementStatus::Advisory,
        platform: Platform::Macos,
        workspace_root: ws.into(),
        started_at: None,
        stopped_at: None,
        error: None,
        provenance: Provenance::Simulated,
    };
    let contract = SecurityContract {
        id: CONTRACT.into(),
        agent_id: AGENT.into(),
        name: "t".into(),
        status: ContractStatus::Active,
        default_effect: DefaultEffect::Deny,
        intent: None,
        proposal_source: None,
        rules: vec![
            rule(
                "rul_1",
                Effect::Allow,
                ActionKind::FileRead,
                &format!("{ws}/**"),
            ),
            rule("rul_2", Effect::Allow, ActionKind::ShellExec, "git"),
            rule(
                "rul_3",
                Effect::Allow,
                ActionKind::NetworkConnect,
                "example.com:443",
            ),
        ],
        approved_at: None,
        provenance: Provenance::Simulated,
        created_at: "2026-12-20T00:00:00Z".into(),
        updated_at: "2026-12-20T00:00:00Z".into(),
    };
    let workspace = sentinel_sandbox::Workspace::new(ws).expect("workspace exists");
    Authorizer::new(session, contract, TOKEN.into(), workspace)
}

/// Creates and returns a canonical workspace dir (macOS `/var` is a symlink to `/private/var`).
fn ws_dir(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("sentinel-hook-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap().to_str().unwrap().to_owned()
}

fn e2e(ws: &str, tool: &str, tool_input: &str, token: &str) -> i32 {
    let a = authorizer(ws);
    let p = server(move |s| serve_one(s, |r: &HookRequest| a.authorize(r)));
    run_hook(&input(tool, tool_input), Some(&p), Some(token), None).code
}

#[test]
fn e2e_read_inside_allowed_outside_denied() {
    let ws = ws_dir("read");
    let ws = ws.as_str();
    assert_eq!(
        e2e(
            ws,
            "Read",
            &format!(r#"{{"file_path":"{ws}/a.txt"}}"#),
            TOKEN
        ),
        0
    );
    assert_eq!(e2e(ws, "Read", r#"{"file_path":"/etc/passwd"}"#, TOKEN), 2);
    assert_eq!(
        e2e(
            ws,
            "Read",
            &format!(r#"{{"file_path":"{ws}/../secret"}}"#),
            TOKEN
        ),
        2
    );
    assert_eq!(e2e(ws, "Read", r#"{"file_path":"relative.txt"}"#, TOKEN), 2);
    assert_eq!(
        e2e(
            ws,
            "Write",
            &format!(r#"{{"file_path":"{ws}/a.txt"}}"#),
            TOKEN
        ),
        2
    );
}

#[test]
fn e2e_bad_token_denied() {
    let ws = ws_dir("token");
    assert_eq!(
        e2e(
            &ws,
            "Read",
            &format!(r#"{{"file_path":"{ws}/a"}}"#),
            "wrong"
        ),
        2
    );
}

#[test]
fn e2e_shell_and_network() {
    let ws = ws_dir("shell");
    let ws = ws.as_str();
    assert_eq!(e2e(ws, "Bash", r#"{"command":"git status"}"#, TOKEN), 0);
    assert_eq!(
        e2e(ws, "Bash", r#"{"command":"/usr/bin/git status"}"#, TOKEN),
        2
    );
    assert_eq!(
        e2e(ws, "Bash", r#"{"command":"git status && curl x"}"#, TOKEN),
        2
    );
    assert_eq!(e2e(ws, "Bash", r#"{"command":"curl x"}"#, TOKEN), 2);
    assert_eq!(
        e2e(ws, "WebFetch", r#"{"url":"https://Example.com/p"}"#, TOKEN),
        0
    );
    assert_eq!(
        e2e(ws, "WebFetch", r#"{"url":"https://evil.com/p"}"#, TOKEN),
        2
    );
}

#[test]
fn authorizer_rejects_wrong_protocol_version() {
    let a = authorizer(&ws_dir("version"));
    let r = HookRequest {
        version: 9,
        session_token: TOKEN.into(),
        tool_name: "Read".into(),
        action_kind: ActionKind::FileRead,
        raw_resource: "/tmp/ws/a".into(),
        cwd: "/tmp".into(),
        tool_use_id: "t".into(),
    };
    assert_eq!(a.authorize(&r).effect, Effect::Deny);
    let _: HookResponse = a.authorize(&HookRequest { version: 1, ..r });
}
