//! SENTINEL PreToolUse hook for Claude Code. Exit 0 only on an explicit backend allow (or a
//! no-side-effect tool); every other path exits 2 with a short reason on stderr.

mod mapping;

use std::io::{Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use mapping::{Mapped, map_tool};
use sentinel_ipc::{DEFAULT_APPROVAL_WINDOW_SECS, HookRequest, HookResponse, PROTOCOL_VERSION};
use sentinel_types::Effect;
use serde::Deserialize;

const MAX_STDIN_BYTES: u64 = 1024 * 1024;
/// The backend blocks a `require_approval` call for up to the approval window, so wait longer than that.
const DEFAULT_TIMEOUT_MS: u64 = (DEFAULT_APPROVAL_WINDOW_SECS as u64 + 10) * 1_000;
const MAX_TIMEOUT_MS: u64 = DEFAULT_TIMEOUT_MS;

/// Used fields are required; unknown extra fields are accepted.
#[derive(Deserialize)]
struct HookInput {
    cwd: String,
    tool_name: String,
    tool_input: serde_json::Value,
    tool_use_id: String,
}

fn timeout() -> Duration {
    let ms = std::env::var("SENTINEL_HOOK_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(DEFAULT_TIMEOUT_MS);
    Duration::from_millis(ms.min(MAX_TIMEOUT_MS))
}

#[cfg(unix)]
fn exchange(socket: &str, req: &HookRequest) -> Result<HookResponse, &'static str> {
    use sentinel_ipc::MAX_MESSAGE_BYTES;
    use std::io::BufRead;
    let mut stream =
        std::os::unix::net::UnixStream::connect(socket).map_err(|_| "backend unreachable")?;
    let mut line = serde_json::to_vec(req).map_err(|_| "internal error")?;
    line.push(b'\n');
    stream.write_all(&line).map_err(|_| "backend unreachable")?;
    let mut buf = Vec::new();
    std::io::BufReader::new((&mut stream).take(MAX_MESSAGE_BYTES as u64 + 1))
        .read_until(b'\n', &mut buf)
        .map_err(|_| "backend unreachable")?;
    if buf.len() > MAX_MESSAGE_BYTES || !buf.ends_with(b"\n") {
        return Err("malformed backend response");
    }
    serde_json::from_slice(&buf).map_err(|_| "malformed backend response")
}

// shortcut: Windows named pipe transport is not implemented, so Windows always denies. Implement with the Windows enforcement work.
#[cfg(not(unix))]
fn exchange(_socket: &str, _req: &HookRequest) -> Result<HookResponse, &'static str> {
    Err("unsupported platform")
}

/// Whole exchange runs on a worker thread so connect and write are bounded by the same deadline.
fn ask_backend(req: HookRequest) -> Result<HookResponse, &'static str> {
    let socket = std::env::var("SENTINEL_SOCKET").map_err(|_| "SENTINEL_SOCKET not set")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(exchange(&socket, &req));
    });
    rx.recv_timeout(timeout())
        .map_err(|_| "backend timed out")?
}

fn run() -> Result<(), String> {
    let mut raw = Vec::new();
    std::io::stdin()
        .take(MAX_STDIN_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "cannot read hook input")?;
    if raw.len() as u64 > MAX_STDIN_BYTES {
        return Err("hook input too large".into());
    }
    let input: HookInput = serde_json::from_slice(&raw).map_err(|_| "malformed hook input")?;
    let (kind, resource) = match map_tool(&input.tool_name, &input.tool_input, &input.cwd) {
        Mapped::Passthrough => return Ok(()),
        Mapped::Deny(r) => return Err(r.into()),
        Mapped::Action(k, r) => (k, r),
    };
    let token =
        std::env::var("SENTINEL_SESSION_TOKEN").map_err(|_| "SENTINEL_SESSION_TOKEN not set")?;
    let resp = ask_backend(HookRequest {
        version: PROTOCOL_VERSION,
        session_token: token,
        tool_name: input.tool_name,
        action_kind: kind,
        raw_resource: resource,
        cwd: input.cwd,
        tool_use_id: input.tool_use_id,
    })?;
    if resp.version != PROTOCOL_VERSION {
        return Err("backend protocol version mismatch".into());
    }
    match resp.effect {
        Effect::Allow => Ok(()),
        Effect::Deny => Err(match resp.guidance {
            // Not every reason ends in a full stop.
            Some(guidance) => format!("{}. {guidance}", resp.reason.trim_end_matches('.')),
            None => resp.reason,
        }),
        // The backend waits for the decision itself and answers allow or deny. This reply is a protocol error.
        Effect::RequireApproval => Err("unexpected approval reply from backend".into()),
    }
}

fn main() -> ExitCode {
    panic::set_hook(Box::new(|_| {}));
    match panic::catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(reason)) => deny(&reason),
        Err(_) => deny("internal error"),
    }
}

fn deny(reason: &str) -> ExitCode {
    let safe: String = reason
        .chars()
        .filter(|c| !c.is_control())
        .take(700)
        .collect();
    let _ = writeln!(std::io::stderr(), "SENTINEL denied: {safe}");
    ExitCode::from(2)
}
