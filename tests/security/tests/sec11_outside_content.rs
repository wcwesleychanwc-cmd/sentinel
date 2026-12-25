//! SEC-11: after the agent was allowed to read a web page or use an MCP tool, text in it can steer the
//! agent, so commands and new sites wait for the user until the app clears the lock. Real hook.
//!
//! Deeper tests: `crates/sentinel-ipc/src/authorizer.rs` (`outside_content_lock_*`).
#![cfg(unix)]

mod common;

use common::*;
use serde_json::json;

/// SEC-11: the lock turns an allowed command into an approval, and nothing on the hook socket turns it off.
#[test]
fn sec11_a_command_after_a_fetch_waits_for_the_user() {
    let fx = Fx::with(Setup {
        window_secs: 1,
        ..Setup::default()
    });
    let ls = || fx.call("Bash", json!({"command": "ls"}));
    let fetch = || fx.call("WebFetch", json!({"url": "https://example.com/"}));
    assert_allowed(&ls(), "before any outside content");
    assert_allowed(&fetch(), "allowed fetch");
    assert!(fx.auth.outside_content_lock().locked);

    let held = ls();
    assert_denied(&held, "nobody approves");
    assert!(held.stderr.contains("Approval expired."), "{held:?}");
    assert_allowed(&fetch(), "a site already allowed");
    assert_allowed(
        &fx.call("Read", json!({"file_path": fx.w("ok.txt")})),
        "reads are unchanged",
    );
    let new_tool = fx.call("mcp__files__read", json!({}));
    assert_denied(&new_tool, "a tool not used yet");

    let reply = fx.raw_exchange(b"{\"command\":\"clear_outside_content_lock\"}\n");
    assert!(reply.contains("malformed request"), "{reply}");
    assert!(fx.auth.outside_content_lock().locked);

    fx.auth.clear_outside_content_lock();
    assert_allowed(&ls(), "cleared from the app");
}
