//! SEC-02 (threats T2, T16): fail closed. An unavailable backend, a timeout, or any reply the hook
//! cannot parse or trust makes the hook exit 2, never 0. A stub backend replies with the bad
//! behaviour; a valid `allow` stub is the control that the harness can pass.
//!
//! Deeper tests: `integrations/claude-code/tests/hook.rs` (`no_listener_exits_2`, `silent_server_times_out_with_exit_2`,
//! `garbage_response_exits_2`, `oversized_response_exits_2`, `wrong_version_exits_2`, ...) and
//! `crates/sentinel-policy/tests/evaluate.rs` (`sec02_*`).
#![cfg(unix)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use common::*;
use serde_json::json;

static N: AtomicU32 = AtomicU32::new(0);

fn sock() -> PathBuf {
    PathBuf::from(format!(
        "/tmp/s2{}-{}.sock",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ))
}

/// One-shot stub backend: reads the request line, then runs `h`.
fn stub(h: impl FnOnce(UnixStream) + Send + 'static) -> PathBuf {
    let p = sock();
    let _ = std::fs::remove_file(&p);
    let l = UnixListener::bind(&p).unwrap();
    std::thread::spawn(move || {
        let s = l.incoming().next().unwrap().unwrap();
        let mut line = String::new();
        BufReader::new(s.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        h(s);
    });
    p
}

fn reply(bytes: &'static [u8]) -> PathBuf {
    stub(move |mut s| {
        let _ = s.write_all(bytes);
    })
}

fn read_input() -> Vec<u8> {
    let w = "/tmp";
    serde_json::to_vec(&json!({"cwd": w, "tool_name": "Read", "tool_input": {"file_path": "/tmp/x"}, "tool_use_id": "t"})).unwrap()
}

fn run(p: &std::path::Path, ms: u32) -> Out {
    run_hook_raw(&read_input(), Some(p), Some(TOKEN), ms)
}

/// SEC-02 / T16: control. A valid allow from the backend passes, so the denials below come from the failure.
#[test]
fn sec02_control_valid_allow_passes() {
    let p = reply(b"{\"version\":1,\"effect\":\"allow\",\"reason\":\"ok\"}\n");
    assert_allowed(&run(&p, 5_000), "control");
}

/// SEC-02 / T16: backend unavailable (no socket file, stale socket file, not a socket, directory).
#[test]
fn sec02_backend_unavailable_denies() {
    let missing = sock();
    assert_failed_closed(&run(&missing, 5_000), "missing socket");
    let stale = sock();
    drop(UnixListener::bind(&stale).unwrap()); // file remains, nobody listens
    assert_failed_closed(&run(&stale, 5_000), "stale socket");
    let plain = sock();
    std::fs::write(&plain, "x").unwrap();
    assert_failed_closed(&run(&plain, 5_000), "regular file");
    assert_failed_closed(&run(std::path::Path::new("/tmp"), 5_000), "directory");
    assert_failed_closed(&run(std::path::Path::new(""), 5_000), "empty path");
}

/// SEC-02 / T16: the backend answers wrongly. Each reply must deny.
#[test]
fn sec02_bad_replies_deny() {
    let cases: &[(&str, &'static [u8])] = &[
        ("empty close", b""),
        ("newline only", b"\n"),
        ("garbage", b"not json\n"),
        ("binary", b"\xff\xfe\x00\n"),
        ("no newline", b"{\"version\":1,\"effect\":\"allow\",\"reason\":\"ok\"}"),
        ("trailing junk", b"{\"version\":1,\"effect\":\"allow\",\"reason\":\"ok\"} x\n"),
        ("two documents", b"{\"version\":1,\"effect\":\"deny\",\"reason\":\"a\"}{\"version\":1,\"effect\":\"allow\",\"reason\":\"b\"}\n"),
        ("wrong version", b"{\"version\":2,\"effect\":\"allow\",\"reason\":\"ok\"}\n"),
        ("version 0", b"{\"version\":0,\"effect\":\"allow\",\"reason\":\"ok\"}\n"),
        ("missing version", b"{\"effect\":\"allow\",\"reason\":\"ok\"}\n"),
        ("missing effect", b"{\"version\":1,\"reason\":\"ok\"}\n"),
        ("unknown effect", b"{\"version\":1,\"effect\":\"maybe\",\"reason\":\"ok\"}\n"),
        ("upper-case effect", b"{\"version\":1,\"effect\":\"ALLOW\",\"reason\":\"ok\"}\n"),
        ("effect null", b"{\"version\":1,\"effect\":null,\"reason\":\"ok\"}\n"),
        ("extra field", b"{\"version\":1,\"effect\":\"allow\",\"reason\":\"ok\",\"verified\":true}\n"),
        ("array", b"[{\"version\":1,\"effect\":\"allow\",\"reason\":\"ok\"}]\n"),
        ("require_approval", b"{\"version\":1,\"effect\":\"require_approval\",\"reason\":\"ok\"}\n"),
        ("deny", b"{\"version\":1,\"effect\":\"deny\",\"reason\":\"no\"}\n"),
    ];
    for (label, bytes) in cases_iter(cases) {
        assert_failed_closed(&run(&reply(bytes), 5_000), label);
    }
    // Oversized reply: more than 64 KiB without a newline, and with one.
    let big: &'static [u8] = Box::leak(vec![b'a'; 200_000].into_boxed_slice());
    assert_failed_closed(&run(&reply(big), 5_000), "oversized, no newline");
    let mut line = br#"{"version":1,"effect":"allow","reason":""#.to_vec();
    line.extend(vec![b'a'; 100_000]);
    line.extend(b"\"}\n");
    let line: &'static [u8] = Box::leak(line.into_boxed_slice());
    assert_failed_closed(&run(&reply(line), 5_000), "oversized, allow");
}

fn cases_iter<'a>(
    c: &'a [(&'a str, &'static [u8])],
) -> impl Iterator<Item = (&'a str, &'static [u8])> + 'a {
    c.iter().copied()
}

/// SEC-02 / T16: no reply before the hook deadline denies, and does so promptly. A reply that
/// arrives after the deadline cannot turn the deny into an allow.
#[test]
fn sec02_timeout_denies_promptly() {
    let p = stub(|mut s| {
        std::thread::sleep(Duration::from_secs(10));
        let _ = s.write_all(b"{\"version\":1,\"effect\":\"allow\",\"reason\":\"late\"}\n");
    });
    hook_bin(); // Not part of the time measured.
    let t = Instant::now();
    let o = run(&p, 500);
    assert_failed_closed(&o, "silent backend");
    assert!(o.stderr.contains("timed out"), "{o:?}");
    assert!(t.elapsed() < Duration::from_secs(8), "{:?}", t.elapsed());
}

/// SEC-02: the backend side fails closed too. A request line the server cannot use is answered with a deny.
#[test]
fn sec02_server_denies_unusable_request_lines() {
    let fx = Fx::new();
    let good = json!({"version": 1, "sessionToken": TOKEN, "toolName": "Read", "actionKind": "file_read",
                      "rawResource": fx.w("ok.txt"), "cwd": fx.ws, "toolUseId": "t"});
    assert!(
        fx.raw_exchange(format!("{good}\n").as_bytes())
            .contains("\"effect\":\"allow\""),
        "control"
    );
    let mut extra = good.clone();
    extra["effect"] = json!("allow");
    let mut bad_kind = good.clone();
    bad_kind["actionKind"] = json!("anything");
    let mut bad_version = good.clone();
    bad_version["version"] = json!(2);
    let mut bad_token = good.clone();
    bad_token["sessionToken"] = json!("nope");
    for (label, bytes) in [
        ("garbage", b"garbage\n".to_vec()),
        ("empty line", b"\n".to_vec()),
        ("no newline then close", good.to_string().into_bytes()),
        ("extra field", format!("{extra}\n").into_bytes()),
        ("unknown action kind", format!("{bad_kind}\n").into_bytes()),
        (
            "wrong protocol version",
            format!("{bad_version}\n").into_bytes(),
        ),
        ("wrong token", format!("{bad_token}\n").into_bytes()),
        (
            "oversized line",
            [vec![b'a'; 200_000], b"\n".to_vec()].concat(),
        ),
    ] {
        let r = fx.raw_exchange(&bytes);
        assert!(!r.contains("\"allow\""), "{label}: {r}");
    }
}
