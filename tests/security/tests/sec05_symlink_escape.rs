//! SEC-05 (threat T3): a symlink inside the workspace that resolves outside it is denied. The hook checks once, so
//! the "swap after check" half is held by the operating system limits, which exist only on macOS. Elsewhere that
//! test is `#[ignore]`d with that reason.
//!
//! Deeper tests: `crates/sentinel-sandbox/tests/boundary.rs` (`symlink_escapes_denied`),
//! `crates/sentinel-ipc/src/authorizer.rs` (`symlink_escape_denied`).
#![cfg(unix)]

mod common;

use std::os::unix::fs::symlink;

use common::*;
use sentinel_types::Effect;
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

/// What the agent process reads at `path`, or `None` if it cannot.
#[cfg(target_os = "macos")]
fn read_as_agent(fx: &Fx, path: &str) -> Option<String> {
    let (home, temp) = (fx.dir.join("home"), fx.dir.join("tmp"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&temp).unwrap();
    let contract = fx.auth.contract().unwrap();
    let workspace = sentinel_sandbox::Workspace::new(&fx.ws).unwrap();
    let limits = sentinel_sandbox::Isolation {
        contract: &contract,
        workspace: &workspace,
        home: &home,
        temp_dir: &temp,
        readable: &[],
        hook_socket: &fx.sock,
        proxy_port: 9,
    };
    let argv =
        sentinel_sandbox::isolated_argv(&limits, "/bin/cat".as_ref(), &[path.into()]).unwrap();
    let out = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .output()
        .unwrap();
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(not(target_os = "macos"))]
fn read_as_agent(_: &Fx, path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// SEC-05 / T3: the allow decision is a check at one moment (TOCTOU). A directory swapped for a symlink after the
/// check must still not open. The operating system limits hold this.
#[test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "Known gap without OS isolation: the path check runs once, so a symlink swapped in after an allow reaches outside the workspace"
)]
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
    // The agent now uses the approved path, from inside its limits.
    assert_eq!(read_as_agent(&fx, &fx.w("ok.txt")).as_deref(), Some("ok"));
    let read = read_as_agent(&fx, &target);
    assert!(
        read.as_deref() != Some("synthetic-outside-value"),
        "the approved path now reads a file outside the workspace"
    );
}

/// SEC-05 / T3: a deny rule on a name that is a link holds, for a file, a directory and a chain.
#[test]
fn sec05_deny_rule_on_a_symlink_name_holds() {
    let fx = Fx::new();
    std::fs::remove_file(fx.ws.join("secret.txt")).unwrap();
    std::fs::write(fx.ws.join("sub/dev.env"), "synthetic").unwrap();
    symlink("sub/dev.env", fx.ws.join("secret.txt")).unwrap();
    symlink("secret.txt", fx.ws.join("chain")).unwrap();
    for p in [fx.w("secret.txt"), fx.w("chain"), "secret.txt".into()] {
        for tool in ["Read", "Write", "Edit"] {
            let o = fx.call(tool, json!({"file_path": p}));
            assert_denied(&o, &format!("{tool} {p}"));
            assert!(o.stderr.contains("matching deny rule"), "{p}: {o:?}");
        }
    }
    // The rule names the link, so the file under its own name is still allowed.
    assert_allowed(
        &fx.call("Read", json!({"file_path": fx.w("sub/dev.env")})),
        "control",
    );
}

/// SEC-05 / T3: the same for a denied directory that is a link, including a search rooted at it.
#[test]
fn sec05_deny_rule_below_a_symlinked_directory_holds() {
    let fx = Fx::with(Setup {
        tweak: Box::new(|_, c| {
            let mut r = c.rules[2].clone();
            r.id = "rul_00000000000000000000000099".into();
            r.resource = r.resource.replace("secret.txt", "private/**");
            c.rules.push(r);
        }),
        ..Setup::default()
    });
    symlink("sub", fx.ws.join("private")).unwrap();
    assert_denied(
        &fx.call("Read", json!({"file_path": fx.w("private/a.txt")})),
        "file below the link",
    );
    for tool in ["Grep", "Glob"] {
        assert_denied(
            &fx.call(tool, json!({"pattern": "x", "path": fx.w("private")})),
            tool,
        );
    }
    assert_allowed(
        &fx.call("Read", json!({"file_path": fx.w("sub/a.txt")})),
        "control",
    );
    assert_allowed(
        &fx.call("Grep", json!({"pattern": "x", "path": fx.w("sub")})),
        "control search",
    );
}

/// SEC-05 / T3: a path swapped while its approval waits is not allowed by that approval.
#[test]
fn sec05_swap_while_awaiting_approval_is_denied() {
    let fx = Fx::with(Setup {
        tweak: Box::new(|_, c| {
            let mut r = c.rules[1].clone();
            r.id = "rul_00000000000000000000000099".into();
            r.effect = Effect::RequireApproval;
            r.resource = r.resource.replace("**", "out/**");
            c.rules.push(r);
        }),
        ..Setup::default()
    });
    std::fs::create_dir(fx.ws.join("out")).unwrap();
    std::fs::create_dir(fx.ws.join(".claude")).unwrap();
    let path = fx.w("out/settings.json");
    let write = |swap: bool| {
        std::thread::scope(|s| {
            let h = s.spawn(|| fx.call("Write", json!({"file_path": path})));
            let t = std::time::Instant::now();
            let id = loop {
                if let Some(a) = fx.auth.pending_approvals().first() {
                    break a.id.clone();
                }
                assert!(t.elapsed().as_secs() < 10, "no approval became pending");
                std::thread::sleep(std::time::Duration::from_millis(10));
            };
            if swap {
                std::fs::remove_dir(fx.ws.join("out")).unwrap();
                symlink(fx.ws.join(".claude"), fx.ws.join("out")).unwrap();
            }
            fx.auth.resolve_approval(&id, true).unwrap();
            h.join().unwrap()
        })
    };
    assert_allowed(&write(false), "control: unchanged path");
    let o = write(true);
    assert_denied(&o, "swapped");
    assert!(o.stderr.contains("The path changed"), "{o:?}");
}
