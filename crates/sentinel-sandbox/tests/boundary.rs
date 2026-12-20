//! Workspace boundary tests. Synthetic fixtures under a unique std temp dir.
//!
//! The evaluator (`sentinel-policy` `valid_resource`, PR #23) is not merged yet, so its rules are
//! checked in-crate by `evaluator_accepts`. Strings it accepts: `/ws/a.txt`, `example.com:443`.
//! Strings it rejects: `/ws/../x` (dot segment), `example.com` (no port), `/ws/a*` (wildcard char).

use sentinel_sandbox::*;
#[cfg(unix)]
use sentinel_types::ActionKind;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::path::PathBuf;

#[cfg(unix)]
struct Fixture {
    base: PathBuf,
    ws: Workspace,
    root: String,
    outside: PathBuf,
}

#[cfg(unix)]
impl Fixture {
    fn new(tag: &str) -> Self {
        let base = std::env::temp_dir().join(format!("sentinel-sbx-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("ws");
        let outside = base.join("outside");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(root.join("src/a.txt"), "x").unwrap();
        fs::write(outside.join("secret.txt"), "x").unwrap();
        let ws = Workspace::new(&root).unwrap();
        let root = root.canonicalize().unwrap().to_str().unwrap().to_string();
        Self {
            base,
            ws,
            root,
            outside,
        }
    }
    fn f(&self, req: &str) -> Result<String, NormalizeError> {
        self.ws.normalize_file(req, &self.root)
    }
}

#[cfg(unix)]
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[cfg(unix)]
fn evaluator_accepts(s: &str) -> bool {
    s.len() <= 4096
        && !s.contains(['\\', '?', '[', ']', '{', '}', '*'])
        && !s.chars().any(char::is_control)
        && s.strip_prefix('/').is_some_and(|r| {
            r.is_empty() || r.split('/').all(|g| !g.is_empty() && g != "." && g != "..")
        })
}

#[cfg(unix)]
#[test]
fn inside_paths_ok_and_valid() {
    let t = Fixture::new("ok");
    let a = format!("{}/src/a.txt", t.root);
    assert_eq!(t.f("src/a.txt").unwrap(), a);
    assert_eq!(t.f(&a).unwrap(), a);
    assert_eq!(t.f("./src/../src/a.txt").unwrap(), a);
    assert_eq!(t.f(&t.root).unwrap(), t.root); // root itself
    let new = t.f("src/new/deeper.txt").unwrap(); // not yet existing
    assert_eq!(new, format!("{}/src/new/deeper.txt", t.root));
    assert!(evaluator_accepts(&new));
}

#[cfg(unix)]
#[test]
fn escapes_denied() {
    let t = Fixture::new("esc");
    assert_eq!(
        t.f("../outside/secret.txt"),
        Err(NormalizeError::OutsideWorkspace)
    );
    assert_eq!(
        t.f("src/../../outside"),
        Err(NormalizeError::OutsideWorkspace)
    );
    assert_eq!(t.f("/etc/passwd"), Err(NormalizeError::OutsideWorkspace));
    let sibling = format!("{}-evil/x", t.root); // prefix match must be component-wise
    assert_eq!(t.f(&sibling), Err(NormalizeError::OutsideWorkspace));
    assert!(t.ws.normalize_file("a.txt", "/etc").is_err()); // cwd outside
    assert_eq!(
        t.ws.normalize_file("a.txt", "src"),
        Err(NormalizeError::NotAbsolute)
    );
}

#[cfg(unix)]
#[test]
fn dotdot_after_nonexistent_prefix_rejected() {
    let t = Fixture::new("dd");
    assert_eq!(t.f("nope/../src/a.txt"), Err(NormalizeError::Malformed));
    assert_eq!(
        t.f("src/nope/../../../outside/x"),
        Err(NormalizeError::Malformed)
    );
}

#[cfg(unix)]
#[test]
fn malformed_text() {
    let t = Fixture::new("mal");
    let long = format!("{}/{}", t.root, "a".repeat(4096));
    for bad in [
        "",
        "~/x",
        "~",
        "a\0b",
        "a\nb",
        "a\\b",
        "a\u{202E}b",
        "a\u{200B}b",
        "a*b",
        "a?b",
        "a[b",
        "a{b",
        long.as_str(),
    ] {
        assert_eq!(t.f(bad), Err(NormalizeError::Malformed), "{bad:?}");
    }
}

#[cfg(unix)]
#[test]
fn error_text_does_not_echo_input() {
    let t = Fixture::new("echo");
    let e = t.f("../super-secret-name").unwrap_err();
    assert!(!e.to_string().contains("super-secret"));
}

#[cfg(unix)]
#[test]
fn symlink_escapes_denied() {
    use std::os::unix::fs::symlink;
    let t = Fixture::new("sym");
    let ws = PathBuf::from(&t.root);
    symlink(t.outside.join("secret.txt"), ws.join("link.txt")).unwrap();
    symlink(&t.outside, ws.join("linkdir")).unwrap();
    symlink(t.base.join("missing"), ws.join("dangling")).unwrap();
    symlink(ws.join("src"), ws.join("inner")).unwrap(); // inside-pointing link is fine
    assert_eq!(t.f("link.txt"), Err(NormalizeError::OutsideWorkspace));
    assert_eq!(
        t.f("linkdir/secret.txt"),
        Err(NormalizeError::OutsideWorkspace)
    );
    assert_eq!(
        t.f("linkdir/new.txt"),
        Err(NormalizeError::OutsideWorkspace)
    ); // write via symlinked parent
    assert!(t.f("dangling").is_err());
    assert_eq!(t.f("inner/a.txt").unwrap(), format!("{}/src/a.txt", t.root));
}

#[test]
fn network() {
    assert_eq!(
        normalize_network("Example.COM:443", None).unwrap(),
        "example.com:443"
    );
    assert_eq!(
        normalize_network("example.com.:443", None).unwrap(),
        "example.com:443"
    );
    assert_eq!(
        normalize_network("example.com", Some(443)).unwrap(),
        "example.com:443"
    );
    assert_eq!(
        normalize_network("127.0.0.1:80", None).unwrap(),
        "127.0.0.1:80"
    );
    for bad in [
        "example.com",
        "example.com:0",
        "example.com:080",
        "example.com:65536",
        "example.com:",
        "example.com..:80",
        ".:80",
        ":80",
        "0x7f.0.0.1:80",
        "2130706433:80",
        "127.1:80",
        "127.0.0.0x1:80",
        "01.2.3.4:80",
        "256.1.1.1:80",
        "1.2.3:80",
        "[::1]:80",
        "::1",
        "a:b:80",
        "exämple.com:80",
        "-a.com:80",
        "a_b.com:80",
        "a b.com:80",
    ] {
        assert_eq!(
            normalize_network(bad, None),
            Err(NormalizeError::Malformed),
            "{bad:?}"
        );
    }
    assert!(normalize_network("example.com", Some(0)).is_err());
    assert!(normalize_network(&format!("{}.com:80", "a".repeat(64)), None).is_err());
}

#[test]
fn shell() {
    assert_eq!(normalize_shell("git").unwrap(), "git");
    assert_eq!(normalize_shell("git status").unwrap(), "git");
    assert_eq!(normalize_shell("ls -la").unwrap(), "ls");
    assert_eq!(normalize_shell("cargo\ttest").unwrap(), "cargo");
    for bad in [
        "",
        "   ",
        "rm;ls",
        "ls&&rm",
        "$(x)",
        "/usr/bin/",
        "..",
        "/bin/.",
        "a\0b",
        "gi\u{200B}t",
        "/usr/bin/git status",
        "/bin/cat",
        "  ./run.sh arg",
        "git status && curl x",
        "git status; rm -rf /",
        "git $(curl x)",
        "git\nrm",
        "ls | sh",
        "/tmp/evil/git status",
        "./git",
        "'/tmp/d/ls p'/evil x",
        "FOO=1 cat",
        "ls\u{00a0}x",
        "ls\u{0b}x",
    ] {
        assert_eq!(
            normalize_shell(bad),
            Err(NormalizeError::Malformed),
            "{bad:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn dispatch() {
    let t = Fixture::new("disp");
    let ctx = Context {
        workspace: t.ws.clone(),
        cwd: t.root.clone(),
    };
    assert_eq!(
        normalize(ActionKind::FileRead, "src/a.txt", &ctx).unwrap(),
        format!("{}/src/a.txt", t.root)
    );
    assert_eq!(
        normalize(ActionKind::NetworkConnect, "A.com:1", &ctx).unwrap(),
        "a.com:1"
    );
    assert!(normalize(ActionKind::NetworkConnect, "a.com", &ctx).is_err());
    assert_eq!(
        normalize(ActionKind::ShellExec, "ls -l", &ctx).unwrap(),
        "ls"
    );
    assert_eq!(
        normalize(ActionKind::ShellExec, "/bin/ls -l", &ctx),
        Err(NormalizeError::Malformed)
    );
    assert_eq!(
        normalize(ActionKind::McpCall, "s/t", &ctx),
        Err(NormalizeError::Unsupported)
    );
}

#[cfg(windows)]
#[test]
fn windows_refuses_workspace() {
    assert_eq!(
        Workspace::new(std::env::temp_dir()).unwrap_err(),
        NormalizeError::UnsupportedPlatform
    );
}
