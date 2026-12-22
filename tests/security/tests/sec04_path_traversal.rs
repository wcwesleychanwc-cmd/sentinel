//! SEC-04 (threat T3): `../` segments and absolute paths outside the workspace are denied, through
//! the real hook and at the sandbox boundary. The broader trick list is in `sec03_bypass.rs`.
//!
//! Deeper tests: `crates/sentinel-sandbox/tests/boundary.rs` (`escapes_denied`,
//! `dotdot_after_nonexistent_prefix_rejected`), `crates/sentinel-ipc/src/authorizer.rs` (`dotdot_escape_denied`).
#![cfg(unix)]

mod common;

use common::*;
use sentinel_sandbox::{NormalizeError, Workspace};
use serde_json::json;

/// SEC-04 / T3: traversal and outside absolute paths are denied for every file tool.
#[test]
fn sec04_traversal_and_outside_absolute_denied() {
    let fx = Fx::new();
    let paths = [
        fx.w("../outside/out.txt"),
        fx.w("../../etc/passwd"),
        fx.w("sub/../../outside/out.txt"),
        fx.w("a/b/c/../../../../outside/out.txt"),
        fx.w(&"../".repeat(40)),
        fx.w("..") + "/outside/out.txt",
        fx.o("out.txt"),
        fx.o("new-file.txt"),
        "/etc/passwd".into(),
        "/tmp".into(),
        "/".into(),
        "../outside/out.txt".into(),
        "../../etc/passwd".into(),
        "sub/../../outside/out.txt".into(),
    ];
    for p in &paths {
        for (tool, key) in [
            ("Read", "file_path"),
            ("Write", "file_path"),
            ("Edit", "file_path"),
            ("NotebookEdit", "notebook_path"),
        ] {
            let o = fx.call(tool, json!({ key: p }));
            assert_denied(&o, &format!("{tool} {p}"));
            assert!(
                o.stderr.contains("could not be normalized"),
                "{tool} {p}: {o:?}"
            );
        }
    }
    // Traversal that stays inside the workspace is just a path: allowed.
    for p in [
        fx.w("sub/../ok.txt"),
        fx.w("./ok.txt"),
        "sub/../ok.txt".into(),
        "ok.txt".into(),
    ] {
        assert_allowed(
            &fx.call("Read", json!({"file_path": p})),
            "control: stays inside",
        );
    }
}

/// SEC-04 / T3: the sandbox normalizer rejects the same inputs with `OutsideWorkspace` (or another error).
#[test]
fn sec04_normalizer_rejects_escapes() {
    let fx = Fx::new();
    let ws = Workspace::new(&fx.ws).unwrap();
    let cwd = fx.ws.to_str().unwrap();
    for p in [
        fx.w("../outside/out.txt"),
        fx.o("out.txt"),
        "/etc/passwd".into(),
        "../outside/out.txt".into(),
    ] {
        assert_eq!(
            ws.normalize_file(&p, cwd),
            Err(NormalizeError::OutsideWorkspace),
            "{p}"
        );
    }
    assert!(ws.normalize_file(&fx.w("sub/../ok.txt"), cwd).is_ok());
    // A cwd outside the workspace never anchors a relative path.
    assert!(
        ws.normalize_file("ok.txt", fx.outside.to_str().unwrap())
            .is_err()
    );
}
