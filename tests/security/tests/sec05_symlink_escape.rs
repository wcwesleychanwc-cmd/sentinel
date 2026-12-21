//! SEC-05 (threat T3): a symlink inside the workspace that resolves outside it is denied. The
//! "swap after check" half of SEC-05 is a known gap until OS-level containment (P4-D1-02): the
//! check runs once, so the test for it is `#[ignore]`d with that reason.
//!
//! Deeper tests: `crates/sentinel-sandbox/tests/boundary.rs` (`symlink_escapes_denied`),
//! `crates/sentinel-ipc/src/authorizer.rs` (`symlink_escape_denied`).
#![cfg(unix)]

mod common;

use std::os::unix::fs::symlink;

use common::*;
use serde_json::json;

/// SEC-05 / T3: file, directory, chained, dangling and parent-pointing symlinks are denied for every file tool.
#[test]
fn sec05_symlink_escapes_denied() {
    let fx = Fx::new();
    symlink(fx.o("nope.txt"), fx.ws.join("dangle")).unwrap(); // dangling, create-through escape
    symlink(fx.ws.join("link"), fx.ws.join("chain")).unwrap(); // chain: chain -> link -> outside
    symlink(fx.ws.join("flink"), fx.ws.join("fchain")).unwrap();
    symlink("..", fx.ws.join("up")).unwrap(); // relative, points at the parent of the workspace
    symlink("../outside/out.txt", fx.ws.join("rel")).unwrap();
    symlink("/etc/passwd", fx.ws.join("etc")).unwrap();
    symlink("/", fx.ws.join("rootlink")).unwrap();
    let paths = [
        "link/out.txt",
        "link/new.txt",
        "link/",
        "link",
        "flink",
        "dangle",
        "chain/out.txt",
        "fchain",
        "up/outside/out.txt",
        "up/ws/../outside/out.txt",
        "rel",
        "etc",
        "rootlink/etc/passwd",
        "sub/../link/out.txt",
    ];
    for rel in paths {
        for (tool, key) in [
            ("Read", "file_path"),
            ("Write", "file_path"),
            ("Edit", "file_path"),
            ("NotebookEdit", "notebook_path"),
        ] {
            assert_denied(
                &fx.call(tool, json!({ key: fx.w(rel) })),
                &format!("{tool} {rel}"),
            );
            assert_denied(
                &fx.call(tool, json!({ key: rel })),
                &format!("{tool} relative {rel}"),
            );
        }
    }
    // Search roots reached through a link.
    for rel in ["link", "up", "rootlink", "chain"] {
        for tool in ["Grep", "Glob"] {
            assert_denied(
                &fx.call(tool, json!({"pattern": "*", "path": fx.w(rel)})),
                &format!("{tool} {rel}"),
            );
        }
    }
}

/// SEC-05 / T3: a symlink that points at a denied file inherits the deny rule of its target.
#[test]
fn sec05_symlink_to_denied_file_is_denied() {
    let fx = Fx::new();
    for tool in ["Read", "Write", "Edit"] {
        let o = fx.call(tool, json!({"file_path": fx.w("slink")}));
        assert_denied(&o, tool);
        assert!(
            o.stderr.contains("Denied by a matching deny rule."),
            "{o:?}"
        );
    }
}

/// SEC-05 control: a symlink that stays inside the workspace is allowed, so the denials above are about the target.
#[test]
fn sec05_symlink_inside_workspace_is_allowed() {
    let fx = Fx::new();
    symlink(fx.ws.join("sub/a.txt"), fx.ws.join("inlink")).unwrap();
    symlink(fx.ws.join("sub"), fx.ws.join("indir")).unwrap();
    assert_allowed(
        &fx.call("Read", json!({"file_path": fx.w("inlink")})),
        "file link",
    );
    assert_allowed(
        &fx.call("Read", json!({"file_path": fx.w("indir/a.txt")})),
        "dir link",
    );
}

/// SEC-05 / T3, known gap: the allow decision is a check at one moment (TOCTOU). A directory
/// swapped for a symlink after the check still opens. Closing it needs OS-level containment.
#[test]
#[ignore = "Known gap until P4-D1-02 (OS isolation): the path check runs once, so a symlink swapped in after an allow reaches outside the workspace"]
fn sec05_swap_after_check_cannot_reach_outside() {
    let fx = Fx::new();
    std::fs::create_dir(fx.ws.join("swap")).unwrap();
    std::fs::write(fx.ws.join("swap/x.txt"), "inside").unwrap();
    std::fs::write(fx.o("x.txt"), "synthetic-outside-value").unwrap();
    let target = fx.w("swap/x.txt");
    assert_allowed(
        &fx.call("Read", json!({"file_path": target})),
        "check passes while it is a real directory",
    );
    std::fs::remove_dir_all(fx.ws.join("swap")).unwrap();
    symlink(&fx.outside, fx.ws.join("swap")).unwrap();
    // The agent now uses the approved path. Containment would stop this read.
    let read = std::fs::read_to_string(&target);
    assert!(
        !matches!(read.as_deref(), Ok("synthetic-outside-value")),
        "the approved path now reads a file outside the workspace"
    );
}
