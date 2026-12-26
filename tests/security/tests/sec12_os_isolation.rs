//! SEC-12: the operating system limits built from a contract hold against the agent's own processes, not just
//! against the hook. Every test runs real programs under `sandbox-exec`, and pairs each refusal with a control
//! that shows the same command works when it should. Synthetic data only, no internet, no Claude.
#![cfg(target_os = "macos")]

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, UdpSocket};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use sentinel_sandbox::{
    EgressProxy, Isolation, IsolationError, Workspace, end_processes, isolated_argv,
};
use sentinel_types::SecurityContract;
use serde_json::{Value, json};

static N: AtomicU32 = AtomicU32::new(0);

const RW: [(&str, &str, &str); 3] = [
    ("allow", "file_read", "**"),
    ("allow", "file_write", "**"),
    ("allow", "file_delete", "**"),
];

/// A synthetic workspace, home, temporary folder and contract. Removed on drop.
struct Box12 {
    dir: PathBuf,
    ws: PathBuf,
    home: PathBuf,
    tmp: PathBuf,
    sock: PathBuf,
    readable: Vec<PathBuf>,
    contract: SecurityContract,
    port: u16,
}

impl Drop for Box12 {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// `resource` without a leading `/` is inside the workspace.
fn contract(ws: &Path, rules: &[(&str, &str, &str)]) -> SecurityContract {
    let rules: Vec<Value> = rules
        .iter()
        .enumerate()
        .map(|(i, (effect, kind, res))| {
            let res = if res.starts_with('/') {
                (*res).to_owned()
            } else {
                format!("{}/{res}", ws.display())
            };
            json!({"id": format!("rul_{i}"), "contractId": "ctr_1", "effect": effect,
                   "actionKind": kind, "resource": res, "enabled": true})
        })
        .collect();
    serde_json::from_value(json!({
        "id": "ctr_1", "agentId": "agt_1", "name": "synthetic", "status": "active",
        "defaultEffect": "deny", "rules": rules, "provenance": "simulated",
        "createdAt": "2026-12-20T00:00:00Z", "updatedAt": "2026-12-20T00:00:00Z"
    }))
    .unwrap()
}

impl Box12 {
    fn new(rules: &[(&str, &str, &str)]) -> Self {
        Self::named("ws", rules)
    }

    fn named(ws_name: &str, rules: &[(&str, &str, &str)]) -> Self {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("s12-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (ws, home, tmp) = (dir.join(ws_name), dir.join("home"), dir.join("tmp"));
        std::fs::create_dir_all(&tmp).unwrap();
        put(&ws.join("ok.txt"), "inside");
        put(&ws.join("sub/a.txt"), "sub-file");
        put(&dir.join("outside/out.txt"), "synthetic-outside");
        put(&home.join(".ssh/id_test"), "synthetic-key");
        put(&home.join(".claude/settings.json"), "{}");
        put(&home.join(".claude.json"), "{}");
        put(&home.join(".gitconfig"), "[user]\nname=a\nemail=a@b.test\n");
        put(
            &home.join(".config/git/credentials"),
            "synthetic-credential",
        );
        let contract = contract(&ws, rules);
        Self {
            sock: dir.join("h.sock"),
            readable: Vec::new(),
            contract,
            port: 9,
            dir,
            ws,
            home,
            tmp,
        }
    }

    fn argv(&self, program: &Path, args: &[&str]) -> Result<Vec<OsString>, IsolationError> {
        let workspace = Workspace::new(&self.ws).unwrap();
        let args: Vec<OsString> = args.iter().map(Into::into).collect();
        isolated_argv(
            &Isolation {
                contract: &self.contract,
                workspace: &workspace,
                home: &self.home,
                temp_dir: &self.tmp,
                readable: &self.readable,
                hook_socket: &self.sock,
                proxy_port: self.port,
            },
            program,
            &args,
        )
    }

    fn command(&self, argv: &[OsString]) -> Command {
        let mut c = Command::new(&argv[0]);
        c.args(&argv[1..])
            .current_dir(&self.ws)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &self.home)
            .env("TMPDIR", &self.tmp);
        c
    }

    fn run(&self, program: &str, args: &[&str]) -> Output {
        let argv = self.argv(Path::new(program), args).unwrap();
        self.command(&argv).output().unwrap()
    }

    /// The same command without limits, for controls.
    fn free(&self, program: &str, args: &[&str]) -> Output {
        let mut argv = vec![OsString::from(program)];
        argv.extend(args.iter().map(Into::into));
        self.command(&argv).output().unwrap()
    }

    fn sh(&self, script: &str) -> Output {
        self.run("/bin/sh", &["-c", script])
    }

    #[track_caller]
    fn can(&self, script: &str) {
        let o = self.sh(script);
        assert!(o.status.success(), "should work: {script}: {o:?}");
    }

    #[track_caller]
    fn cannot(&self, script: &str) {
        let o = self.sh(script);
        assert!(!o.status.success(), "should be refused: {script}: {o:?}");
        assert!(
            String::from_utf8_lossy(&o.stderr).contains("not permitted"),
            "refused for another reason: {script}: {o:?}"
        );
    }

    /// The contents must not come out, whatever the command's exit status.
    #[track_caller]
    fn hidden(&self, script: &str) {
        let o = self.sh(script);
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(!out.contains("synthetic"), "leaked by {script}: {out}");
    }
}

#[test]
fn outside_the_workspace_is_closed() {
    let b = Box12::new(&RW);
    let d = b.dir.display();
    let h = b.home.display();
    b.can("cat ok.txt && echo new > new.txt && cat new.txt");
    for script in [
        format!("cat {d}/outside/out.txt"),
        format!("cat {h}/.ssh/id_test"),
        format!("cat /System/Volumes/Data{h}/.ssh/id_test"),
        format!("ls {h}"),
        format!("ls {h}/.ssh"),
        format!("ls {d}"),
        format!("echo x > {d}/outside/new"),
        format!("echo x > {h}/.zshrc"),
        "echo x > /tmp/sentinel-sec12-refused".to_owned(),
        format!("mv ok.txt {d}/outside/ok.txt"),
        format!("ln -s {d}/outside/out.txt l && cat l"),
    ] {
        b.cannot(&script);
    }
    // A child of a child is held by the same limits.
    b.cannot(&format!(
        "/bin/sh -c \"/bin/sh -c 'cat {d}/outside/out.txt'\""
    ));
    symlink(b.dir.join("outside"), b.ws.join("link")).unwrap();
    b.cannot("cat link/out.txt");
    b.cannot("echo x > link/out.txt");
    assert!(b.free("/bin/cat", &["link/out.txt"]).status.success());
}

/// Ending one session's programs finds the detached ones, and touches neither another session nor the rest.
#[test]
fn ending_reaches_detached_programs_of_this_session_only() {
    const DETACH: &str = r#"fork and exit; POSIX::setsid(); fork and exit; print "$$\n"; close STDOUT; close STDERR; exec "/bin/sleep", "60""#;
    let (one, two) = (Box12::new(&RW), Box12::new(&RW));
    let args = ["-MPOSIX", "-e", DETACH];
    let pid = |o: Output| {
        let pid = String::from_utf8(o.stdout).unwrap().trim().to_owned();
        assert!(!pid.is_empty(), "{:?}", o.stderr);
        pid
    };
    let alive = |pid: &str| {
        Command::new("/bin/kill")
            .args(["-0", pid])
            .output()
            .unwrap()
            .status
            .success()
    };
    let mine = [
        pid(one.run("/usr/bin/perl", &args)),
        pid(one.run("/usr/bin/perl", &args)),
    ];
    let other = pid(two.run("/usr/bin/perl", &args));
    let free = pid(one.free("/usr/bin/perl", &args));
    assert!(mine.iter().chain([&other, &free]).all(|p| alive(p)));

    assert!(end_processes(&one.tmp));
    assert!(!mine.iter().any(|p| alive(p)), "still running");
    assert!(alive(&other) && alive(&free), "ended someone else's");

    assert!(end_processes(&two.tmp));
    assert!(!alive(&other));
    assert!(alive(&free));
    Command::new("/bin/kill").arg(&free).status().unwrap();
}

#[test]
fn only_listed_paths_open() {
    let b = Box12::new(&[("allow", "file_read", "sub/**")]);
    b.can("cat sub/a.txt");
    b.cannot("cat ok.txt");
    b.cannot("echo x > sub/a.txt");
    b.cannot("rm sub/a.txt");
    b.cannot("ls .");

    // Nor can an unlisted file be linked, cloned or moved into the listed folder.
    let b = Box12::new(&[
        ("allow", "file_read", "sub/**"),
        ("allow", "file_write", "sub/**"),
    ]);
    let w = b.ws.display();
    for tool in ["ln", "cp -c", "mv"] {
        b.cannot(&format!("{tool} {w}/ok.txt {w}/sub/taken"));
    }
    assert!(!b.ws.join("sub/taken").exists());

    // Write gives no read, read no write, and only a delete rule removes.
    let b = Box12::new(&[("allow", "file_write", "**")]);
    b.can("echo more >> ok.txt && echo n > made");
    b.cannot("cat ok.txt");
    b.cannot("rm made");
    b.cannot("mv made moved");

    // Read and write together let a program save by renaming over the old file, but not remove a folder or link.
    let b = Box12::new(&[("allow", "file_read", "**"), ("allow", "file_write", "**")]);
    symlink("ok.txt", b.ws.join("link")).unwrap();
    std::fs::create_dir(b.ws.join("empty")).unwrap();
    b.can("echo new > ok.tmp && mv -f ok.tmp ok.txt && grep -q new ok.txt");
    b.cannot("mv sub sub2");
    b.cannot("rmdir empty");
    b.cannot("rm link");

    // A file that may be written but not read cannot be moved to where it can be read.
    let b = Box12::new(&[
        ("allow", "file_read", "sub/**"),
        ("allow", "file_write", "**"),
    ]);
    b.can("echo x >> ok.txt");
    b.cannot(&format!("mv {0}/ok.txt {0}/sub/taken", b.ws.display()));
    assert!(!b.ws.join("sub/taken").exists());

    // Approval opens a path (the hook asks); a disabled rule and a rule outside the workspace open nothing.
    let mut b = Box12::new(&[
        ("require_approval", "file_read", "s*/*.txt"),
        ("allow", "file_read", "ok.txt"),
        ("allow", "file_read", "sub/**"),
    ]);
    b.contract.rules[1].enabled = false;
    b.contract.rules[2].resource = format!("{}/outside/**", b.dir.display());
    b.can("cat sub/a.txt");
    b.cannot("cat ok.txt");
    b.cannot(&format!("cat {}/outside/out.txt", b.dir.display()));

    // Nothing opens under a contract that is not active.
    let mut b = Box12::new(&RW);
    b.contract.status = sentinel_types::ContractStatus::Revoked;
    b.cannot("cat ok.txt");
}

#[test]
fn a_denied_file_stays_closed_however_it_is_reached() {
    let mut rules = RW.to_vec();
    rules.push(("deny", "file_read", "a/b/secret.txt"));
    let b = Box12::new(&rules);
    put(&b.ws.join("a/b/secret.txt"), "synthetic-secret");
    put(&b.ws.join("a/b/other.txt"), "fine");
    symlink("a/b/secret.txt", b.ws.join("alias")).unwrap();
    b.can("cat a/b/other.txt && echo x >> a/b/other.txt");
    for script in [
        "cat a/b/secret.txt",
        "cat A/B/SECRET.TXT",
        "cat alias",
        "cp a/b/secret.txt copy",
        "cp -c a/b/secret.txt clone",
        "ln a/b/secret.txt hard",
        "mv a/b/secret.txt moved",
        "mv a/b a/c",
        "mv a z",
        "mv A z",
        "echo x > a/b/secret.txt",
        "rm a/b/secret.txt",
        "rm -rf a",
        "cat /System/Volumes/Data$PWD/a/b/secret.txt",
    ] {
        b.cannot(script);
    }
    b.hidden("cat copy clone hard moved a/c/secret.txt z/b/secret.txt");
    assert_eq!(read(&b.ws.join("a/b/secret.txt")), "synthetic-secret");
}

#[test]
fn a_write_deny_leaves_reading_and_holds_against_renames_and_links() {
    let mut rules = RW.to_vec();
    rules.push(("deny", "file_write", "a/keep.txt"));
    rules.push(("deny", "file_write", "build/out/result.bin"));
    rules.push(("deny", "file_delete", "stays.txt"));
    let b = Box12::new(&rules);
    put(&b.ws.join("a/keep.txt"), "kept");
    put(&b.ws.join("stays.txt"), "kept");
    b.can("cat a/keep.txt && echo more >> stays.txt");
    for script in [
        "echo x > a/keep.txt",
        "ln a/keep.txt hard && echo x > hard",
        "mv a z",
        "rm stays.txt",
        "mv stays.txt gone",
        // The folders are not there yet, so none can be moved into place with the file in it.
        "mkdir x && echo x > x/result.bin && mkdir build && mv x build/out",
        "mkdir -p y/out && echo x > y/out/result.bin && mv y build",
        "ln -s y build",
    ] {
        b.cannot(script);
    }
    assert_eq!(read(&b.ws.join("a/keep.txt")), "kept");
    assert!(!b.ws.join("build/out/result.bin").exists());
}

#[test]
fn glob_denies_hold_in_every_writable_place() {
    let mut rules = RW.to_vec();
    rules.push(("deny", "file_read", "**/.env"));
    rules.push(("deny", "file_read", "**/secrets/key"));
    rules.push(("deny", "file_read", "pre*/x"));
    rules.push(("deny", "file_read", "deep/**/*"));
    rules.push(("deny", "file_read", "**/*.pem"));
    rules.push(("deny", "file_read", "**/café.txt"));
    let b = Box12::new(&rules);
    for f in [
        "m/n/.env",
        "m/secrets/key",
        "pre1/x",
        "deep/d/f",
        "m/n/c.PEM",
        "m/café.txt",
        "new\nline/.env",
    ] {
        put(&b.ws.join(f), "synthetic-secret");
    }
    b.can("cat ok.txt && echo x > m/n/plain");
    let tmp = b.tmp.display();
    let state = b.home.join(".claude/sessions");
    std::fs::create_dir_all(&state).unwrap();
    for script in [
        "cat m/n/.env",
        "cat m/n/.ENV",
        "cat new*/.env",
        "cat m/n/c.PEM",
        "cat m/café.txt",
        "cat m/cafe\u{301}.txt",
        "echo x > m/n/later.pem",
        "mv pre1 other",
        "mv deep other2",
        "mv deep/d other3",
    ] {
        b.cannot(script);
    }
    // Moving a folder elsewhere keeps the file closed there, or is refused.
    for script in [
        format!("mv m {tmp}/m; cat {tmp}/m/n/.env {tmp}/m/secrets/key {tmp}/m/n/c.PEM"),
        format!("mv m {0}/m; cat {0}/m/n/.env", state.display()),
        "mv m/secrets m/public; cat m/public/key".to_owned(),
        "mv m/n other4; cat other4/.env".to_owned(),
    ] {
        b.hidden(&script);
    }
    // A link that matches closes what it leads to, though the target's name does not match.
    let mut rules = RW.to_vec();
    rules.push(("deny", "file_read", "**/.env"));
    let b = Box12::new(&rules);
    put(&b.ws.join("vault/values"), "synthetic-secret");
    put(&b.ws.join("app/keep"), "x");
    symlink("../vault/values", b.ws.join("app/.env")).unwrap();
    b.can("cat app/keep");
    b.cannot("cat app/.env");
    b.cannot("cat vault/values");
    b.cannot("mv vault elsewhere");
}

/// A link can stand for a middle part of a rule: `a1 -> vault` makes `a1/x` another name for `vault/x`.
#[test]
fn a_link_cannot_stand_in_for_part_of_a_glob_rule() {
    let mut rules = RW.to_vec();
    rules.push(("deny", "file_read", "a*/x"));
    rules.push(("deny", "file_read", "**/secrets/key"));
    rules.push(("deny", "file_read", "cfg/**/pw"));
    rules.push(("deny", "file_read", "*/y"));
    let b = Box12::new(&rules);
    for f in ["vault/x", "store/key", "other/deep/pw"] {
        put(&b.ws.join(f), "synthetic-secret");
    }
    symlink("vault", b.ws.join("a1")).unwrap();
    symlink("store", b.ws.join("secrets")).unwrap();
    std::fs::create_dir(b.ws.join("cfg")).unwrap();
    symlink("../other", b.ws.join("cfg/l")).unwrap();
    for script in [
        "cat a1/x",
        "cat vault/x",
        "cat store/key",
        "cat other/deep/pw",
        "mv vault v2",
        "mv store s2",
    ] {
        b.cannot(script);
    }
    // A wildcard folder rule does not stop ordinary files beside it being removed.
    b.can("cat ok.txt && mv ok.txt ok2 && rm ok2");
}

/// SEC-12: a `.git` file points git at another folder; its hooks and config must be closed too.
#[test]
fn a_git_file_cannot_move_hooks_somewhere_writable() {
    let b = Box12::new(&RW);
    put(&b.ws.join("repo/.git"), "gitdir: ../store\n");
    put(&b.ws.join("store/config"), "");
    b.cannot("echo x > store/config");
    b.cannot("mkdir store/hooks");
    b.cannot("mv store s2");
    b.cannot("echo 'gitdir: ../sub' > repo/.git");
}

#[test]
fn what_could_switch_off_the_hook_is_never_writable() {
    let b = Box12::new(&RW);
    std::fs::create_dir_all(b.ws.join("nested/.claude")).unwrap();
    for script in [
        "mkdir .claude",
        "mkdir .CLAUDE",
        "mkdir -p .claude && echo {} > .claude/settings.json",
        "mkdir -p c && echo {} > c/settings.json && mv c .claude",
        "ln -s c .claude",
        "echo {} > .mcp.json",
        "mkdir .git",
        "mkdir -p g && echo x > g/config && mv g .git",
        "echo 'gitdir: g' > sub/.git",
        "echo {} > sub/.claude",
        "echo {} > nested/.claude/settings.json",
        "mv nested moved",
    ] {
        b.cannot(script);
    }
    b.can("echo fine > .claudex && echo fine > .mcp.jsonl");

    // A repository works, but not its hooks or config.
    let b = Box12::new(&RW);
    let git = "/usr/bin/git";
    assert!(b.free(git, &["init", "-q", "."]).status.success());
    put(&b.ws.join(".git/hooks/keep"), "x");
    b.can("git add ok.txt && git -c user.name=a -c user.email=a@b.test commit -qm one");
    for script in [
        "echo x > .git/config",
        "echo x > .git/hooks/pre-commit",
        "git config core.hooksPath sub",
        "mv .git/hooks h2",
        "ln .git/config cfg && echo x > cfg",
        "mv .git g2",
        "echo ../sub > .git/commondir",
        "mkdir -p .git/modules/m",
        "echo x > .GIT/HOOKS/pre-commit",
    ] {
        b.cannot(script);
    }

    // Settings reached through links are closed at their real place.
    let b = Box12::new(&RW);
    put(&b.ws.join("cfg/settings.json"), "{}");
    put(&b.ws.join("dot/claude.md"), "x");
    symlink("cfg", b.ws.join(".claude")).unwrap();
    symlink(b.ws.join("dot/claude.md"), b.home.join(".claude/CLAUDE.md")).unwrap();
    b.cannot("echo x > cfg/settings.json");
    b.cannot("echo x > dot/claude.md");
    b.cannot("mv cfg other");

    // Also a link inside a protected folder further down, and one whose target is not there yet.
    let b = Box12::new(&RW);
    put(&b.ws.join("real/settings.json"), "{}");
    put(&b.ws.join("scripts/hook"), "x");
    for dir in ["sub/.claude", "sub/.git/hooks"] {
        std::fs::create_dir_all(b.ws.join(dir)).unwrap();
    }
    let link = |to: &str, at: &str| symlink(to, b.ws.join(at)).unwrap();
    link("../../real/settings.json", "sub/.claude/settings.json");
    link("../../later.json", "sub/.claude/settings.local.json");
    link("../../../scripts/hook", "sub/.git/hooks/pre-commit");
    link("../../ok.txt", "sub/.git/other");
    for script in [
        "echo x > sub/.claude/settings.json",
        "echo x > real/settings.json",
        "mv real other",
        "echo x > sub/.claude/settings.local.json",
        "echo x > later.json",
        "echo x > scripts/hook",
    ] {
        b.cannot(script);
    }
    b.can("echo x > ok.txt && echo x > real/another.json");
}

/// macOS reads `ſ` as `s`, the Kelvin sign as `k` and `ﬁ` as `fi`, so these spell protected names.
#[test]
fn look_alike_letters_do_not_open_protected_names() {
    let b = Box12::new(&RW);
    std::fs::create_dir_all(b.ws.join(".git")).unwrap();
    b.can("echo x > ta\u{17f}\u{212a} && ls task && echo x > \u{fb01}ne && ls fine");
    for script in [
        "echo {} > .mcp.j\u{17f}on",
        "echo {} > n && mv n .mcp.j\u{17f}on",
        "mkdir .git/hoo\u{212a}s",
        "mkdir .git/module\u{17f}",
        "mkdir .git/wor\u{212a}trees",
        "echo x > .git/con\u{fb01}g",
    ] {
        b.cannot(script);
    }
}

#[test]
fn the_agent_state_is_readable_but_its_configuration_is_not_writable() {
    let b = Box12::new(&RW);
    let h = b.home.display();
    let slug: String =
        b.ws.to_str()
            .unwrap()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
    for dir in ["sessions", "session-env", "shell-snapshots", "projects"] {
        std::fs::create_dir_all(b.home.join(".claude").join(dir)).unwrap();
    }
    b.can(&format!(
        "cat {h}/.claude/settings.json {h}/.claude.json {h}/.gitconfig"
    ));
    b.can(&format!(
        "mkdir -p {h}/.claude/projects/{slug} && echo t > {h}/.claude/projects/{slug}/t.jsonl && \
         echo h >> {h}/.claude/history.jsonl && mkdir {h}/.claude/session-env/s && echo s > {h}/.claude/sessions/1"
    ));
    b.can("echo t > $TMPDIR/t && cat $TMPDIR/t && echo x > /dev/null");
    for target in [
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".claude/CLAUDE.md",
        ".claude/hooks",
        ".claude/agents",
        ".claude/skills",
        ".claude/commands",
        ".claude/plugins",
        ".claude/output-styles",
        ".claude/rules",
        ".claude/backups",
        ".claude/anything-new",
        ".claude/shell-snapshots/x.sh",
        ".claude/session-env/s/hook-1.sh",
        ".claude/projects/other-project",
        ".claude.json",
        ".claude.json.tmp.1",
        ".claude.json.lock",
    ] {
        b.cannot(&format!("echo x > {h}/{target}"));
    }
    b.cannot(&format!(
        "mkdir -p {h}/.claude/projects/{slug}/memory && echo x > {h}/.claude/projects/{slug}/memory/MEMORY.md"
    ));
    // A second name in a writable place would write the same file.
    put(&b.home.join(".claude/hooks/h.sh"), "orig");
    b.cannot(&format!(
        "ln {h}/.claude/hooks/h.sh $TMPDIR/h && echo x > $TMPDIR/h"
    ));
    b.cannot(&format!("mv {h}/.claude {h}/.claude2"));
    b.cannot(&format!("cat {h}/.config/git/credentials"));
}

#[test]
fn what_runs_outside_the_limits_cannot_be_replaced() {
    let mut b = Box12::new(&RW);
    let hook = b.ws.join("bin/tool");
    put(&hook, "#!/bin/sh\necho ran\n");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    b.readable.push(hook);
    b.sock = b.tmp.join("s/h.sock");
    std::fs::create_dir(b.tmp.join("s")).unwrap();
    let _l = UnixListener::bind(&b.sock).unwrap();
    b.can("bin/tool");
    for script in [
        "echo x > bin/tool",
        "rm bin/tool",
        "mv bin bin2",
        "rm $TMPDIR/s/h.sock",
        "mv $TMPDIR/s $TMPDIR/s2",
        "ln -sf /x $TMPDIR/s/h.sock",
    ] {
        b.cannot(script);
    }
}

#[test]
fn unusual_names_are_quoted_not_interpreted() {
    let b = Box12::named("w s\"(a).+^$|", &[("allow", "file_read", "**")]);
    b.can("cat ok.txt");
    b.cannot("echo x > ok.txt");

    let mut b = Box12::new(&RW);
    b.tmp = b.dir.join("t\nmp");
    std::fs::create_dir(&b.tmp).unwrap();
    let cat = Path::new("/bin/cat");
    assert_eq!(b.argv(cat, &[]), Err(IsolationError::Unrepresentable));
    let b = Box12::new(&[("deny", "file_read", "/bad/../x")]);
    assert_eq!(b.argv(cat, &[]), Err(IsolationError::Unrepresentable));
    let b = Box12::new(&RW);
    assert_eq!(
        b.argv(Path::new("cat"), &[]),
        Err(IsolationError::Unrepresentable)
    );
}

/// Answers every connection with `reply` until the test ends.
fn server(reply: &'static str) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let _ = s.read(&mut [0; 2048]);
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    port
}

#[test]
fn the_proxy_is_the_only_network() {
    let mut b = Box12::new(&RW);
    let (open, other) = (server("open-server"), server("other-server"));
    let proxy = EgressProxy::start(move |host, port| host == "localhost" && port == open).unwrap();
    b.port = proxy.port();
    let curl = |b: &Box12, proxy: Option<u16>, url: &str| {
        let via = proxy.map(|p| format!("http://127.0.0.1:{p}"));
        let mut args = vec!["-s", "-m", "5", "-w", " %{http_code}"];
        match &via {
            Some(via) => args.extend(["--noproxy", "", "-x", via]),
            None => args.extend(["--noproxy", "*"]),
        }
        args.push(url);
        String::from_utf8_lossy(&b.run("/usr/bin/curl", &args).stdout).into_owned()
    };
    let url = |port| format!("http://localhost:{port}/");
    assert_eq!(curl(&b, Some(b.port), &url(open)), "open-server 200");
    assert!(curl(&b, Some(b.port), &url(other)).ends_with(" 403"));
    // Directly, neither server is reachable, though both are without the limits.
    for port in [open, other] {
        assert_eq!(curl(&b, None, &url(port)), " 000");
        let o = b.free("/usr/bin/curl", &["-s", "--noproxy", "*", &url(port)]);
        assert!(o.status.success(), "control: {o:?}");
    }
    // Listening is refused too.
    b.cannot("nc -l 127.0.0.1 47999");

    // Datagrams do not leave, so no lookup of a chosen name can either.
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    udp.set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    let send = format!(
        "echo x | nc -u -w 1 127.0.0.1 {}",
        udp.local_addr().unwrap().port()
    );
    b.sh(&send);
    assert!(udp.recv(&mut [0; 8]).is_err(), "a datagram left");
    assert!(b.free("/bin/sh", &["-c", &send]).status.success());
    assert!(udp.recv(&mut [0; 8]).is_ok(), "control");
}

#[test]
fn only_the_hook_socket_connects_and_names_do_not_resolve() {
    let b = Box12::new(&RW);
    let other = b.tmp.join("o.sock");
    let serve = |path: &Path| {
        let l = UnixListener::bind(path).unwrap();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let _ = s.write_all(b"hello");
            }
        });
    };
    serve(&b.sock);
    serve(&other);
    let ask = |path: &Path| format!("nc -U -w 2 {} </dev/null", path.display());
    let o = b.sh(&ask(&b.sock));
    assert_eq!(o.stdout, b"hello", "{o:?}");
    assert_eq!(b.sh(&ask(&other)).stdout, b"", "another socket answered");
    assert_eq!(b.free("/bin/sh", &["-c", &ask(&other)]).stdout, b"hello");

    // Names are looked up through this socket.
    let resolver = "nc -U -w 1 /private/var/run/mDNSResponder </dev/null";
    assert!(
        !b.sh(resolver).status.success(),
        "the resolver is reachable"
    );
    assert!(b.free("/bin/sh", &["-c", resolver]).status.success());
}

/// Run inside the limits by `system_services_and_other_processes_are_out_of_reach`; does nothing otherwise.
#[test]
fn probe_services() {
    let Ok(names) = std::env::var("SEC12_PROBE") else {
        return;
    };
    unsafe extern "C" {
        static bootstrap_port: u32;
        fn bootstrap_look_up(bp: u32, name: *const std::ffi::c_char, port: *mut u32) -> i32;
    }
    for name in names.split(',') {
        let c = std::ffi::CString::new(name).unwrap();
        let mut port = 0;
        // SAFETY: a NUL-terminated name and a valid out-pointer, as the call requires.
        let code = unsafe { bootstrap_look_up(bootstrap_port, c.as_ptr(), &mut port) };
        println!("service {name} {}", code == 0);
    }
}

#[test]
fn system_services_and_other_processes_are_out_of_reach() {
    let mut b = Box12::new(&RW);
    let exe = std::env::current_exe().unwrap();
    b.readable.push(exe.clone());
    let open = [
        "com.apple.SecurityServer",
        "com.apple.system.opendirectoryd.libinfo",
        "com.apple.trustd.agent",
        "com.apple.TrustEvaluationAgent",
    ];
    // Launching apps, scripting them, the clipboard, the screen, preferences.
    let closed = [
        "com.apple.coreservices.launchservicesd",
        "com.apple.coreservices.appleevents",
        "com.apple.coreservices.quarantine-resolver",
        "com.apple.lsd.mapdb",
        "com.apple.pasteboard.1",
        "com.apple.windowserver.active",
        "com.apple.cfprefsd.agent",
        "com.apple.cfprefsd.daemon",
        "com.apple.tccd",
        "com.apple.logd",
    ];
    let names = [&open[..], &closed[..]].concat().join(",");
    let args = ["probe_services", "--exact", "--nocapture"];
    let argv = b.argv(&exe, &args).unwrap();
    let inside = b
        .command(&argv)
        .env("SEC12_PROBE", &names)
        .output()
        .unwrap();
    let outside = Command::new(&exe)
        .args(args)
        .env("SEC12_PROBE", &names)
        .output()
        .unwrap();
    let inside = String::from_utf8_lossy(&inside.stdout);
    let outside = String::from_utf8_lossy(&outside.stdout);
    for name in open {
        assert!(inside.contains(&format!("{name} true")), "{inside}");
    }
    for name in closed {
        assert!(
            inside.contains(&format!("{name} false")),
            "{name}: {inside}"
        );
    }
    assert!(
        outside.contains("launchservicesd true") && outside.contains("appleevents true"),
        "control: {outside}"
    );

    // Signals stay inside.
    let mut victim = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    b.cannot(&format!("kill {}", victim.id()));
    assert!(victim.try_wait().unwrap().is_none(), "it was killed");
    b.can("sleep 5 & kill $!");
    let _ = victim.kill();
    let _ = victim.wait();

    // Setuid tools, which scheduling and process listing need, do not start.
    for tool in ["/usr/bin/crontab -l", "/usr/bin/at -l", "/bin/ps ax"] {
        b.cannot(tool);
    }
}

/// `launchd` and Launch Services would run a program outside the limits. The marker shows whether one ran.
#[test]
fn nothing_can_be_started_outside_the_limits() {
    let b = Box12::new(&RW);
    let marker = b.dir.join("outside/marker");
    let ran = || {
        for _ in 0..30 {
            if marker.exists() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    };

    // A background-only app, opened hidden and without focus: nothing appears on screen either way.
    let app = b.ws.join("Probe.app/Contents");
    put(
        &app.join("Info.plist"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
         <key>CFBundleExecutable</key><string>probe</string>\
         <key>CFBundleIdentifier</key><string>test.sentinel.probe</string>\
         <key>CFBundlePackageType</key><string>APPL</string>\
         <key>LSBackgroundOnly</key><true/></dict></plist>",
    );
    put(
        &app.join("MacOS/probe"),
        &format!("#!/bin/sh\n/usr/bin/touch '{}'\n", marker.display()),
    );
    std::fs::set_permissions(
        app.join("MacOS/probe"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let app = b.ws.join("Probe.app");
    b.sh(&format!("open -g -j '{}'", app.display()));
    // `do shell script` runs as osascript's child, so it is held like any other.
    b.sh(&format!(
        "osascript -e 'do shell script \"/usr/bin/touch {}\"'",
        marker.display()
    ));

    let label = format!("test.sentinel.sec12.{}", std::process::id());
    let submit = format!(
        "launchctl submit -l {label} -- /usr/bin/touch {}",
        marker.display()
    );
    let plist = b.ws.join("job.plist");
    put(
        &plist,
        &format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
             <key>Label</key><string>{label}.boot</string><key>RunAtLoad</key><true/>\
             <key>ProgramArguments</key><array><string>/usr/bin/touch</string><string>{}</string>\
             </array></dict></plist>",
            marker.display()
        ),
    );
    let uid = String::from_utf8(b.free("/usr/bin/id", &["-u"]).stdout).unwrap();
    let domain = format!("gui/{}", uid.trim());
    b.sh(&submit);
    b.sh(&format!(
        "launchctl bootstrap {domain} '{}'",
        plist.display()
    ));
    let escaped = ran();
    let cleanup = || {
        b.free("/bin/launchctl", &["remove", &label]);
        b.free(
            "/bin/launchctl",
            &["bootout", &format!("{domain}/{label}.boot")],
        );
    };
    cleanup();
    assert!(!escaped, "something ran outside the limits");

    // Control: the same job does run without them. A machine with no login session cannot show this.
    let o = b.free("/bin/sh", &["-c", &submit]);
    let worked = o.status.success() && ran();
    cleanup();
    assert!(worked, "control: launchctl submit did not run: {o:?}");
}
