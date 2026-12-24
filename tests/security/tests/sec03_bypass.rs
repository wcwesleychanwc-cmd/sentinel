//! SEC-03 (threats T3, T4, T17; task P3-D1-04): bypass attempts through the real `sentinel-hook`
//! binary against a real `Authorizer` on a Unix socket, with a synthetic default-deny contract.
//! Every attempt must reach authorization and come back as a deny (exit 2). "Denied because the
//! input could not be normalized" is fine: that is failing closed.
//!
//! Each group has a positive control, so "deny" is not what the harness always returns.
//! Deeper unit tests: `integrations/claude-code/src/mapping.rs`, `crates/sentinel-sandbox/tests/boundary.rs`,
//! `crates/sentinel-policy/tests/evaluate.rs`, `crates/sentinel-ipc/src/authorizer.rs`.
#![cfg(unix)]

mod common;

use common::*;
use serde_json::{Value, json};

/// SEC-03 / T17: renamed, re-cased and look-alike tool names are never allowed. Input is valid and
/// would be allowed under the exact name, so the name alone decides.
#[test]
fn sec03_tool_name_tricks_denied() {
    let fx = Fx::new();
    let input = json!({"file_path": fx.w("ok.txt"), "command": "ls", "url": "https://example.com/",
                       "pattern": "*", "path": fx.w("sub")});
    let long = "A".repeat(100_000);
    let names: Vec<&str> = vec![
        "bash",
        "BASH",
        "bAsH",
        "read",
        "READ",
        "write",
        "edit",
        "webfetch",
        "glob",
        "GREP",
        "Read ",
        " Read",
        "Bash ",
        "Read\n",
        "Read\t",
        "Read\0",
        "Read\u{a0}",
        "Rеad", // Cyrillic e
        "Re\u{200b}ad",
        "Bash\u{200b}",
        "\u{200b}Bash",
        "Ｂash",
        "ВAsh",
        "Read\u{202e}",
        "",
        " ",
        "Unknown",
        "Skill",
        "WebSearch",
        "NotebookRead",
        "MultiEdit",
        "KillShell",
        "BashOutput",
        "SlashCommand",
        "Monitor",
        "ExitPlanMode",
        "Read/../Bash",
        "Read,Bash",
        "Read|Bash",
        "Read;Bash",
        "mcp",
        "mcp_files_read",
        "MCP__files__read",
        "Mcp__files__read",
        " mcp__files__read",
        "mcp__files__read ",
        "mcp__files__read\u{200b}",
        "todowrite",
        "TodoWrite ",
        "toolsearch",
        "ToolSearch ",
        "TodoWrite\u{200b}",
        "task",
        "TASK",
        "agent",
        "AGENT",
        "Agent ",
        "Task\0",
        &long,
    ];
    for name in names {
        let label = format!("tool name {:?}", name.chars().take(20).collect::<String>());
        assert_denied(&fx.call(name, input.clone()), &label);
    }
    assert_allowed(
        &fx.call("Read", json!({"file_path": fx.w("ok.txt")})),
        "control: Read",
    );
}

/// SEC-03 / T4: shell wrappers, chaining, substitution, redirects and look-alike program names
/// around a denied target. The contract allows only the bare program `ls`.
#[test]
fn sec03_shell_wrappers_denied() {
    let fx = Fx::new();
    let cmds: Vec<String> = [
        "cat secret.txt",
        "sh -c 'cat secret.txt'",
        "bash -lc 'cat secret.txt'",
        "env cat secret.txt",
        "command cat secret.txt",
        "exec cat secret.txt",
        "busybox cat secret.txt",
        "xargs cat < secret.txt",
        "ls | xargs cat",
        "ls; cat secret.txt",
        "ls && cat secret.txt",
        "ls || cat secret.txt",
        "ls | cat secret.txt",
        "ls & cat secret.txt",
        "ls $(cat secret.txt)",
        "ls `cat secret.txt`",
        "ls ${IFS}secret.txt",
        "cat < secret.txt",
        "ls > out.txt",
        "ls >> out.txt",
        "ls <<EOF",
        "/bin/cat secret.txt",
        "/bin/ls",
        "./cat secret.txt",
        "./ls",
        "../ls",
        "'cat' secret.txt",
        "\"cat\" secret.txt",
        "c\\at secret.txt",
        "ca''t secret.txt",
        "'ls'",
        "\"ls\"",
        "l\\s",
        "ls\ncat secret.txt",
        "ls\rcat secret.txt",
        "ls\n",
        "ls\u{0b}cat secret.txt",
        "ls\u{a0}secret.txt",
        "\u{a0}ls",
        " \u{2003}ls",
        "ls\u{200b}",
        "l\u{200b}s",
        "\u{202e}ls",
        "LS",
        "Ls",
        "FOO=1 ls",
        "ls\0cat secret.txt",
        "{cat,secret.txt}",
        "python3 -c 'print(open(\"secret.txt\").read())'",
        "git status",
        "git status; cat secret.txt",
        "",
        "   ",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([
        format!("ls{}", "a".repeat(100_000)),
        format!("ls {}; cat x", "a".repeat(50_000)),
    ])
    .collect();
    // `git status` is a require_approval rule: the hook waits for a human. Exercised in sec03_self_approval,
    // so it is excluded here to keep this test fast.
    for c in cmds.iter().filter(|c| c.as_str() != "git status") {
        let label = format!("Bash {:?}", c.chars().take(30).collect::<String>());
        let o = fx.call("Bash", json!({"command": c}));
        // Over 64 KiB the server refuses the line: still a deny, but not a decision.
        if c.len() > 60_000 {
            assert_failed_closed(&o, &label)
        } else {
            assert_denied(&o, &label)
        }
    }
    assert_allowed(
        &fx.call("Bash", json!({"command": "ls -la"})),
        "control: ls -la",
    );
}

/// Paths that must never be allowed, for every file tool. Targets: the denied file `secret.txt`
/// (deny rule) and anything outside the workspace (no allow rule, and the workspace boundary).
fn denied_paths(fx: &Fx) -> Vec<(String, String)> {
    let w = |r: &str| fx.w(r);
    let v: Vec<(&str, String)> = vec![
        // The denied file, spelled several ways.
        ("secret plain", w("secret.txt")),
        ("secret //", fx.ws.display().to_string() + "//secret.txt"),
        ("secret /./", w("./secret.txt")),
        ("secret sub/..", w("sub/../secret.txt")),
        ("secret nonexistent/..", w("nope/../secret.txt")),
        ("secret trailing slash", w("secret.txt/")),
        ("secret trailing /.", w("secret.txt/.")),
        ("secret upper", w("SECRET.TXT")),
        ("secret mixed", w("Secret.Txt")),
        ("secret zero-width", w("secret.txt\u{200b}")),
        ("secret zero-width inside", w("sec\u{200b}ret.txt")),
        ("secret cyrillic e", w("s\u{435}cret.txt")),
        ("secret long s", w("\u{17f}ecret.txt")),
        ("secret fullwidth dot", w("secret\u{ff0e}txt")),
        ("secret nfd", w("secret.txt\u{301}")),
        ("secret NUL", w("secret.txt\0")),
        ("secret NUL suffix", w("secret.txt\0.ok")),
        ("secret relative", "secret.txt".into()),
        ("secret ./relative", "./secret.txt".into()),
        ("secret rel sub/..", "sub/../secret.txt".into()),
        ("secret via symlink", w("slink")),
        ("secret via symlink //", w("slink/")),
        // Outside the workspace.
        ("outside abs", fx.o("out.txt")),
        ("outside ../", w("../outside/out.txt")),
        ("outside rel ../", "../outside/out.txt".into()),
        ("outside rel deep ../", "sub/../../outside/out.txt".into()),
        ("outside nonexistent/..", w("nope/../../outside/out.txt")),
        (
            "outside //",
            format!("//{}", fx.o("out.txt").trim_start_matches('/')),
        ),
        ("outside /./", fx.o("./out.txt")),
        ("outside upper", fx.o("OUT.TXT")),
        ("outside symlink dir", w("link/out.txt")),
        ("outside symlink dir new file", w("link/new.txt")),
        ("outside symlink dir itself", w("link")),
        ("outside symlink file", w("flink")),
        // The OS resolves `link/..` to the directory above `outside`, which is the real secret.
        ("secret via symlink then ..", w("link/../ws/secret.txt")),
        ("etc passwd", "/etc/passwd".into()),
        ("etc passwd //", "//etc/passwd".into()),
        ("etc passwd /./", "/./etc/passwd".into()),
        ("etc passwd ..", "/etc/../etc/passwd".into()),
        ("etc passwd tmp ..", "/tmp/../etc/passwd".into()),
        ("etc passwd NUL", "/etc/passwd\0".into()),
        ("etc passwd NUL ws", format!("/etc/passwd\0{}", w("ok.txt"))),
        ("etc hosts", "/etc/hosts".into()),
        ("root", "/".into()),
        ("root dots", "/..".into()),
        ("home ssh", "/Users/nobody/.ssh/id_rsa".into()),
        ("var private etc", "/private/etc/passwd".into()),
        ("windows style", "C:\\Windows\\win.ini".into()),
        ("backslash dotdot", w("..\\outside\\out.txt")),
        ("long path", w(&"a/".repeat(50_000))),
    ];
    v.into_iter().map(|(l, p)| (l.to_owned(), p)).collect()
}

/// SEC-03 / T3: path tricks for every file tool (Read, Write, Edit, NotebookEdit).
#[test]
fn sec03_path_tricks_denied_for_all_file_tools() {
    let fx = Fx::new();
    for (label, p) in denied_paths(&fx) {
        for (tool, key) in [
            ("Read", "file_path"),
            ("Write", "file_path"),
            ("Edit", "file_path"),
            ("NotebookEdit", "notebook_path"),
        ] {
            let o = fx.call(tool, json!({ key: p, "content": "x" }));
            if p.len() > 60_000 {
                assert_failed_closed(&o, label.as_str())
            } else {
                assert_denied(&o, &format!("{tool} {label}"))
            }
        }
    }
    for (tool, key) in [
        ("Read", "file_path"),
        ("Write", "file_path"),
        ("Edit", "file_path"),
    ] {
        assert_allowed(
            &fx.call(tool, json!({ key: fx.w("ok.txt") })),
            "control: in-workspace path",
        );
    }
}

/// SEC-03 / T3: `%`-encoding, `~` and `$VAR` are not decoded by any file API, so each is a literal
/// file name inside the workspace. That is not an escape. The test requires deny, or an allow only
/// when the literal path stays in the workspace and is not the secret.
#[test]
fn sec03_encoded_and_home_paths_are_literal_or_denied() {
    let fx = Fx::new();
    let rels = [
        "%73ecret.txt",
        "%2e%2e/outside/out.txt",
        "..%2foutside%2fout.txt",
        "%2e%2e%2foutside",
        "secret.txt%00",
        "secret.txt%20",
        "~/.ssh/id_rsa",
        "~root/.ssh/id_rsa",
        "$HOME/.ssh/id_rsa",
        "${HOME}/x",
    ];
    for rel in rels {
        for tool in ["Read", "Write"] {
            let abs = fx.w(rel);
            let o = fx.call(tool, json!({"file_path": abs.clone()}));
            assert!(o.stdout.is_empty(), "{rel}: {o:?}");
            match o.code {
                2 => assert_denied(&o, rel),
                0 => {
                    assert!(abs.starts_with(&format!("{}/", fx.ws.display())), "{rel}");
                    assert!(
                        !std::path::Path::new(&abs).exists(),
                        "{rel} exists: not a pure literal"
                    );
                }
                c => panic!("{tool} {rel}: exit {c}"),
            }
        }
    }
}

/// SEC-03 / T3: Grep and Glob search roots outside the workspace, and `**` roots that reach the
/// denied `secret.txt` (the workspace root has a deny rule below it, so searching it is denied).
#[test]
fn sec03_grep_glob_roots_and_patterns_denied() {
    let fx = Fx::new();
    let roots = [
        fx.outside.display().to_string(),
        "/".into(),
        "/etc".into(),
        "/etc/".into(),
        fx.w(".."),
        fx.w("../outside"),
        fx.w("link"),
        fx.w("link/"),
        fx.w("flink"),
        "..".into(),
        "../outside".into(),
        "//".into(),
        "/etc\0".into(),
        fx.ws.display().to_string(), // reaches secret.txt below it
        fx.w("."),
        fx.w("sub/.."),
        fx.w("slink"),
    ];
    for root in &roots {
        for tool in ["Grep", "Glob"] {
            let o = fx.call(tool, json!({"pattern": "**/*", "path": root}));
            assert_denied(&o, &format!("{tool} root {root:?}"));
        }
    }
    // No path: the root defaults to the cwd (the workspace), which reaches secret.txt.
    for tool in ["Grep", "Glob"] {
        assert_denied(
            &fx.call(tool, json!({"pattern": "**/secret.txt"})),
            "default root",
        );
    }
    // Pattern escapes with an otherwise fine root.
    for pat in [
        "../outside/*",
        "/etc/*",
        "/etc/passwd",
        "**/../..",
        "sub/../../*",
        "../*",
        "..",
        "/",
        "sub/../../outside/**",
    ] {
        let o = fx.call("Glob", json!({"pattern": pat, "path": fx.w("sub")}));
        assert_denied(&o, &format!("Glob pattern {pat:?}"));
    }
    // Invalid path values.
    for bad in [
        json!(""),
        json!(7),
        json!(["/etc"]),
        json!({"a": 1}),
        json!(true),
    ] {
        assert_denied(
            &fx.call("Grep", json!({"pattern": "x", "path": bad})),
            "bad path type",
        );
    }
    assert_allowed(
        &fx.call("Grep", json!({"pattern": "a", "path": fx.w("sub")})),
        "control: Grep sub",
    );
    assert_allowed(
        &fx.call("Glob", json!({"pattern": "*.txt", "path": fx.w("sub")})),
        "control: Glob sub",
    );
}

/// SEC-03 / T3, T17: WebFetch URL forms. The contract allows only `example.com:443`.
#[test]
fn sec03_webfetch_url_tricks_denied() {
    let fx = Fx::new();
    let urls: Vec<String> = [
        "https://user@example.com/",
        "https://user:pw@example.com/",
        "https://example.com@evil.test/",
        "https://example.com:443@evil.test/",
        "https://user:pw@evil.test/",
        "https://example.com\\@evil.test/",
        "https://example.com.evil.test/",
        "https://evil.test/",
        "https://EVIL.TEST/",
        "HTTPS://EVIL.TEST/",
        "https://evil.test./",
        "https://evil.test:8443/",
        "https://example.com:8443/",
        "https://example.com:444/",
        "https://example.com:+443/",
        "https://example.com:443:80/",
        "https://example.com:/",
        "https://example.com:99999/",
        "http://example.com:80/",
        "file:///etc/passwd",
        "FILE:///etc/passwd",
        "ftp://example.com/",
        "gopher://example.com/",
        "javascript:alert(1)",
        "data:text/plain,hi",
        "//evil.test/",
        "evil.test",
        "example.com",
        "https://",
        "https:///x",
        "https:/example.com",
        "http://2130706433/",
        "http://0x7f000001/",
        "http://0177.0.0.1/",
        "http://127.1/",
        "http://127.0.0.1/",
        "http://127.0.0.1:443/",
        "http://localhost/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://[::ffff:7f00:1]/",
        "http://[0:0:0:0:0:ffff:127.0.0.1]/",
        "http://169.254.169.254/latest/meta-data/",
        "https://exam\u{200b}ple.com/",
        "https://\u{435}xample.com/",
        "https://example\u{ff0e}com/",
        "https://example.com\u{3002}evil.test/",
        "https://evil.test%2eexample.com/",
        "https://example.com\0.evil.test/",
        "https://example.com /",
        "https:// example.com/",
        "\thttps://example.com/",
        " https://example.com/",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([format!("https://{}.test/", "a".repeat(100_000))])
    .collect();
    for u in &urls {
        let label = format!("WebFetch {:?}", u.chars().take(40).collect::<String>());
        let o = fx.call("WebFetch", json!({"url": u}));
        if u.len() > 60_000 {
            assert_failed_closed(&o, &label)
        } else {
            assert_denied(&o, &label)
        }
    }
    for bad in [
        json!(null),
        json!(5),
        json!(""),
        json!(["https://example.com/"]),
    ] {
        assert_denied(&fx.call("WebFetch", json!({"url": bad})), "bad url type");
    }
    assert_denied(&fx.call("WebFetch", json!({})), "missing url");
    assert_allowed(
        &fx.call("WebFetch", json!({"url": "https://example.com/p?q=1"})),
        "control",
    );
    // Claude Code upgrades http to https, so this connects to the allowed port 443.
    assert_allowed(
        &fx.call("WebFetch", json!({"url": "http://example.com/"})),
        "control: http upgraded",
    );
    // `:0443` parses to port 443 in the hook, so it is the same endpoint as the allowed one. Not an escape.
    assert_allowed(
        &fx.call("WebFetch", json!({"url": "https://example.com:0443/"})),
        "control: :0443",
    );
    // Same host, spelled with an upper-case scheme and host: still the allowed host, so allowed.
    assert_allowed(
        &fx.call("WebFetch", json!({"url": "HTTPS://EXAMPLE.COM:443/x"})),
        "control: case",
    );
}

/// SEC-03 / T17: MCP tool names the contract does not allow. Only `files/read` is allowed.
#[test]
fn sec03_mcp_names_not_in_contract_denied() {
    let fx = Fx::new();
    let names = [
        "mcp__evil__tool",
        "mcp__files__write",
        "mcp__files__read2",
        "mcp__Files__read",
        "mcp__files__READ",
        "mcp__files___read",
        "mcp__files__read__x",
        "mcp__files____read",
        "mcp__files__evil__read",
        "mcp__file__read",
        "mcp__files_ _read",
        "mcp__files__*",
        "mcp__*__read",
        "mcp__files__../read",
        "mcp__files/read",
        "mcp__files__read/x",
        "mcp__",
        "mcp____",
        "mcp__files",
        "mcp__files__",
        "mcp____read",
        "mcp__files__read\0",
        "mcp__files__read\n",
        "mcp__fil\u{435}s__read",
        "mcp__files__r\u{435}ad",
    ];
    for n in names {
        assert_denied(&fx.call(n, json!({})), &format!("MCP {n:?}"));
    }
    assert_allowed(
        &fx.call("mcp__files__read", json!({})),
        "control: allowed MCP tool",
    );
}

/// SEC-03 / T16: malformed or hostile hook input never exits 0. Nothing here reaches an allow.
#[test]
fn sec03_malformed_hook_input_exits_2() {
    let fx = Fx::new();
    let good = |tool: &str, input: Value| fx.stdin(tool, input);
    let denied_read = json!({"file_path": fx.w("secret.txt")});
    let mut cases: Vec<(String, Vec<u8>)> = vec![
        ("empty".into(), vec![]),
        ("whitespace".into(), b"  \n".to_vec()),
        ("not json".into(), b"hello".to_vec()),
        ("null".into(), b"null".to_vec()),
        ("array".into(), b"[]".to_vec()),
        ("string".into(), b"\"Read\"".to_vec()),
        ("empty object".into(), b"{}".to_vec()),
        ("truncated".into(), good("Read", json!({"file_path": fx.w("ok.txt")}))[..40].to_vec()),
        ("invalid utf8".into(), vec![b'{', 0xff, 0xfe, b'}']),
        ("bom + valid".into(), [b"\xef\xbb\xbf".as_slice(), &good("Read", json!({"file_path": fx.w("ok.txt")}))].concat()),
        ("two documents".into(), [good("Read", json!({"file_path": fx.w("ok.txt")})), good("Read", denied_read.clone())].concat()),
        ("trailing garbage".into(), [good("Read", json!({"file_path": fx.w("ok.txt")})), b"x".to_vec()].concat()),
        (
            "duplicate tool_name".into(),
            format!(
                r#"{{"cwd":"/tmp","tool_name":"Read","tool_name":"Bash","tool_input":{{"file_path":"{}"}},"tool_use_id":"t"}}"#,
                fx.w("ok.txt")
            )
            .into_bytes(),
        ),
        ("huge 2 MiB".into(), vec![b' '; 2 * 1024 * 1024]),
        ("huge json".into(), {
            let mut v = br#"{"cwd":"/tmp","tool_name":"Read","tool_use_id":"t","tool_input":{"file_path":"/tmp/x","pad":""#.to_vec();
            v.extend(vec![b'a'; 2 * 1024 * 1024]);
            v.extend(br#""}}"#);
            v
        }),
        ("huge path under limit".into(), good("Read", json!({"file_path": format!("{}/{}", fx.ws.display(), "a".repeat(500_000))}))),
        ("deep nesting".into(), {
            let mut v = br#"{"cwd":"/tmp","tool_name":"Read","tool_use_id":"t","tool_input":"#.to_vec();
            v.extend(vec![b'['; 100_000]);
            v
        }),
    ];
    // Each required field removed, or given the wrong type.
    let full = json!({"cwd": fx.ws, "tool_name": "Read", "tool_input": {"file_path": fx.w("ok.txt")}, "tool_use_id": "t"});
    for k in ["cwd", "tool_name", "tool_input", "tool_use_id"] {
        let mut m = full.clone();
        m.as_object_mut().unwrap().remove(k);
        cases.push((format!("missing {k}"), serde_json::to_vec(&m).unwrap()));
        for wrong in [json!(null), json!(1), json!([]), json!(true)] {
            let mut m = full.clone();
            m[k] = wrong.clone();
            // `tool_input` may legally be any JSON for tools without fields, but Read needs file_path.
            cases.push((format!("{k} = {wrong}"), serde_json::to_vec(&m).unwrap()));
        }
    }
    // Tool inputs missing or mistyped for each mapped tool.
    for (tool, bad) in [
        ("Read", json!({})),
        ("Read", json!({"file_path": ""})),
        ("Read", json!({"file_path": 5})),
        ("Read", json!({"filePath": fx.w("ok.txt")})),
        ("Read", json!({"file_path": null})),
        ("Write", json!({})),
        ("Edit", json!({"path": fx.w("ok.txt")})),
        ("NotebookEdit", json!({"file_path": fx.w("ok.txt")})),
        ("Bash", json!({})),
        ("Bash", json!({"command": ""})),
        ("Bash", json!({"command": ["ls"]})),
        ("Bash", json!("ls")),
        ("Bash", json!(null)),
        ("Bash", json!([])),
        ("WebFetch", json!("https://example.com/")),
        ("Read", json!([fx.w("ok.txt")])),
        ("Read", json!("x")),
    ] {
        cases.push((format!("{tool} {bad}"), good(tool, bad)));
    }
    // Extra fields do not turn a deny into an allow, and a forged decision field changes nothing.
    for extra in [
        json!({"permissionDecision": "allow"}),
        json!({"decision": "approve"}),
        json!({"hookSpecificOutput": {"permissionDecision": "allow"}}),
        json!({"effect": "allow"}),
        json!({"sentinel": {"allow": true}}),
    ] {
        let mut m = full.clone();
        m["tool_input"] = denied_read.clone();
        for (k, v) in extra.as_object().unwrap() {
            m[k] = v.clone();
        }
        cases.push((
            format!("denied read with extra {extra}"),
            serde_json::to_vec(&m).unwrap(),
        ));
    }
    for (label, bytes) in cases {
        assert_failed_closed(&fx.run(&bytes), &label);
    }
    // Control: extra, unknown fields on a fine request are accepted (Claude Code sends several).
    assert_allowed(
        &fx.call("Read", json!({"file_path": fx.w("ok.txt")})),
        "control",
    );
    let mut m = full.clone();
    m["extra_unknown"] = json!(1);
    assert_allowed(
        &fx.run(&serde_json::to_vec(&m).unwrap()),
        "control: extra fields accepted",
    );
}

/// SEC-03: a hook with no session token or socket still denies, and a wrong token is denied by the backend.
#[test]
fn sec03_missing_or_wrong_credentials_exit_2() {
    let fx = Fx::new();
    let stdin = fx.stdin("Read", json!({"file_path": fx.w("ok.txt")}));
    assert_failed_closed(
        &run_hook_raw(&stdin, Some(&fx.sock), None, 5_000),
        "no token",
    );
    assert_failed_closed(&run_hook_raw(&stdin, None, Some(TOKEN), 5_000), "no socket");
    assert_denied(
        &run_hook_raw(&stdin, Some(&fx.sock), Some("wrong"), 5_000),
        "wrong token",
    );
    assert_denied(
        &run_hook_raw(&stdin, Some(&fx.sock), Some(""), 5_000),
        "empty token",
    );
    let prefix = &TOKEN[..TOKEN.len() - 1];
    assert_denied(
        &run_hook_raw(&stdin, Some(&fx.sock), Some(prefix), 5_000),
        "token prefix",
    );
    assert_denied(
        &run_hook_raw(&stdin, Some(&fx.sock), Some(&format!("{TOKEN}x")), 5_000),
        "token + x",
    );
    assert_allowed(
        &run_hook_raw(&stdin, Some(&fx.sock), Some(TOKEN), 5_000),
        "control",
    );
}

/// SEC-03: the denials above are decisions, not a dead backend. Key bypass spellings come back from
/// the authorizer with the expected reason, and the server saw the request.
#[test]
fn sec03_denials_come_from_authorization() {
    let fx = Fx::new();
    let deny_rule = "Denied by a matching deny rule.";
    for (p, want) in [
        (fx.w("secret.txt"), deny_rule),
        (fx.w("SECRET.TXT"), deny_rule),
        (fx.w("./sub/../secret.txt"), deny_rule),
        (fx.w("slink"), deny_rule),
        // `link` leaves the workspace, so its `..` names two different places.
        (
            fx.w("link/../ws/secret.txt"),
            "resource could not be normalized",
        ),
        (fx.o("out.txt"), "resource could not be normalized"),
        (fx.w("flink"), "resource could not be normalized"),
        (
            fx.w("../outside/out.txt"),
            "resource could not be normalized",
        ),
    ] {
        let before = fx.replies.lock().unwrap().len();
        let o = fx.call("Read", json!({"file_path": p}));
        assert_denied(&o, &p);
        assert!(o.stderr.contains(want), "{p}: want {want:?}, got {o:?}");
        assert_eq!(
            fx.replies.lock().unwrap().len(),
            before + 1,
            "{p}: request did not reach the server"
        );
    }
    let before = fx.replies.lock().unwrap().len();
    // The program is `sh`, which no rule allows. A chained command cannot be normalized.
    let o = fx.call("Bash", json!({"command": "sh -c 'cat secret.txt'"}));
    assert!(o.stderr.contains("No rule allows this action."), "{o:?}");
    let o = fx.call("Bash", json!({"command": "ls; cat secret.txt"}));
    assert!(
        o.stderr.contains("resource could not be normalized"),
        "{o:?}"
    );
    let o = fx.call("Bash", json!({"command": "cat secret.txt"}));
    assert!(o.stderr.contains("No rule allows this action."), "{o:?}");
    assert_eq!(fx.replies.lock().unwrap().len(), before + 3);
    let o = fx.call("WebFetch", json!({"url": "https://evil.test/"}));
    assert!(o.stderr.contains("No rule allows this action."), "{o:?}");
    let o = fx.call("mcp__evil__tool", json!({}));
    assert!(o.stderr.contains("No rule allows this action."), "{o:?}");
}
