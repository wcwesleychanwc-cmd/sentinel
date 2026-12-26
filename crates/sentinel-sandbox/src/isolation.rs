//! Operating system limits for the agent process, built from the contract.
//!
//! macOS: a deny-default Seatbelt profile for `sandbox-exec`. The limits are the outer bound of the contract:
//! `allow` and `require_approval` open a file (the hook does the asking), everything else stays closed, and the
//! deny lines are written last because a later line wins.
//!
//! What these limits do not stop:
//! - shortcut: the keychain service is open (sign-in needs it), so anything `/usr/bin/security` may read or
//!   change without a prompt is reachable. Upgrade when the agent can sign in without the keychain.
//! - shortcut: macOS gives no profile rule for `sysctl KERN_PROCARGS2`, so the arguments and environment of the
//!   user's other non-Apple processes are readable. Keep secrets out of them.
//! - shortcut: a hard link to a denied file that already exists under another name stays readable.
//! - shortcut: Seatbelt's `localhost` includes this machine's own network addresses, so another program listening
//!   on the proxy's port number on one of them is reachable.
//! - shortcut: the limits are fixed when the agent starts. Revoking the contract closes the network (the proxy
//!   asks again) and the hook, not files already opened, so the app ends the session (`end_processes`).
//! - shortcut: certificate services run outside the limits and may fetch URLs named in a certificate.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use sentinel_types::SecurityContract;

use crate::Workspace;

/// What the limits are built from. Every path must be absolute.
pub struct Isolation<'a> {
    pub contract: &'a SecurityContract,
    pub workspace: &'a Workspace,
    pub home: &'a Path,
    /// The session's own temporary folder: the only place outside the workspace and the agent's own state
    /// that the agent may write.
    pub temp_dir: &'a Path,
    /// Files and folders the agent must read and run besides the system: its own program, the hook.
    pub readable: &'a [PathBuf],
    /// The only Unix socket the agent may connect to.
    pub hook_socket: &'a Path,
    /// The only network destination: `EgressProxy` on this loopback port.
    pub proxy_port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationError {
    /// This operating system has no supported mechanism.
    UnsupportedPlatform,
    /// The operating system's isolation tool is missing.
    Unavailable,
    /// A path or rule cannot be turned into a limit, so no limit is guessed.
    Unrepresentable,
}

impl fmt::Display for IsolationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnsupportedPlatform => "isolation is not supported on this operating system",
            Self::Unavailable => "the operating system's isolation tool is missing",
            Self::Unrepresentable => "a path or rule cannot be turned into an isolation limit",
        })
    }
}

impl std::error::Error for IsolationError {}

/// The full argument list that runs `program` with `args` inside the limits. The first item is the program to start.
#[cfg(target_os = "macos")]
pub fn isolated_argv(
    limits: &Isolation,
    program: &Path,
    args: &[OsString],
) -> Result<Vec<OsString>, IsolationError> {
    const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
    if !Path::new(SANDBOX_EXEC).is_file() {
        return Err(IsolationError::Unavailable);
    }
    if !program.is_absolute() {
        return Err(IsolationError::Unrepresentable);
    }
    let mut argv: Vec<OsString> = vec![
        SANDBOX_EXEC.into(),
        "-p".into(),
        macos::profile(limits)?.into(),
        program.into(),
    ];
    argv.extend_from_slice(args);
    Ok(argv)
}

/// The full argument list that runs `program` with `args` inside the limits. The first item is the program to start.
#[cfg(not(target_os = "macos"))]
pub fn isolated_argv(
    _limits: &Isolation,
    _program: &Path,
    _args: &[OsString],
) -> Result<Vec<OsString>, IsolationError> {
    Err(IsolationError::UnsupportedPlatform)
}

/// Ends every process that runs inside the limits built with this `temp_dir`, detached ones too, and says whether
/// none is left. `temp_dir` must be the resolved path, and different for every session.
#[cfg(target_os = "macos")]
pub fn end_processes(temp_dir: &Path) -> bool {
    macos::end_processes(temp_dir)
}

/// No other platform starts a process inside limits, so there is nothing to end.
#[cfg(not(target_os = "macos"))]
pub fn end_processes(_temp_dir: &Path) -> bool {
    true
}

#[cfg(target_os = "macos")]
mod macos {
    use std::collections::HashSet;
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::fmt::Write as _;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use sentinel_policy::pattern::{matches_folded, valid_rule_pattern};
    use sentinel_types::{ActionKind, ContractStatus, Effect, PolicyRule};

    use super::{Isolation, IsolationError};
    use IsolationError::Unrepresentable;

    const HEADER: &str = r#"(version 1)
(deny default)
; Not system.sb: it opens many system services, and a later deny does not close them.
(import "dyld-support.sb")
(allow process-exec* process-fork)
(allow signal (target same-sandbox))
(allow process-info* (target same-sandbox))
(allow sysctl-read)
; Keychain sign-in, the user's own name (git, node, python), and certificate checks (claude, curl).
(allow mach-lookup
    (global-name "com.apple.SecurityServer")
    (global-name "com.apple.system.opendirectoryd.libinfo")
    (global-name "com.apple.trustd.agent")
    (global-name "com.apple.TrustEvaluationAgent"))
(allow pseudo-tty)
(allow file-read* file-write* file-ioctl
    (regex "^/dev/(null|zero|random|urandom|tty|ptmx|dtracehelper)$") (subpath "/dev/fd"))
; Another terminal's device would let the agent read the user's typing, so only ptys made inside open.
(allow file-ioctl (regex "^/dev/ttys[0-9]+$"))
(allow file-read* file-write*
    (require-all (regex "^/dev/ttys[0-9]+$") (extension "com.apple.sandbox.pty")))
; Path lookup, `stat` and `getcwd` need this everywhere. It shows that a file exists, its size and where a link
; points, never contents or a folder's listing.
(allow file-read-metadata)
(allow file-read* (literal "/")
    (subpath "/usr") (subpath "/bin") (subpath "/sbin") (subpath "/System/Library") (subpath "/System/Cryptexes")
    (subpath "/System/Volumes/Preboot/Cryptexes") (subpath "/Library/Apple") (subpath "/Library/Developer")
    (subpath "/Library/Keychains") (subpath "/Library/Preferences")
    (subpath "/opt/homebrew") (subpath "/private/etc") (subpath "/private/var/db/timezone")
    (literal "/private/var/db/xcode_select_link") (subpath "/private/var/select"))
"#;

    /// Write without unlink. Unlink comes with a write rule only for ordinary files that may also be read:
    /// programs save by renaming a new file over the old one, and keeping its name does not protect a file that
    /// may be emptied. One that may not be read could be moved to where it can. The rest needs a delete rule.
    const WRITE: &str = "file-write-create file-write-data file-write-mode file-write-flags \
                         file-write-times file-write-xattr";

    /// Every write. Seatbelt puts a rule naming one operation above a `file-write*` rule whatever their order,
    /// so a deny must name each operation any line above allows.
    const NO_WRITE: &str = "file-write* file-write-create file-write-data file-write-mode file-write-flags \
                            file-write-times file-write-xattr file-write-unlink";

    /// What Claude Code writes under `~/.claude` to run. Everything else there, including what it may add later,
    /// is closed: settings, hooks, agents, skills, commands, plugins and instructions all run or steer code.
    const STATE_DIRS: [&str; 10] = [
        "cache",
        "debug",
        "file-history",
        "paste-cache",
        "plans",
        "session-env",
        "sessions",
        "tasks",
        "todos",
        "statsig",
    ];
    const STATE_FILES: [&str; 3] = [
        "history.jsonl",
        "stats-cache.json",
        "mcp-needs-auth-cache.json",
    ];

    /// In the workspace these can switch off the hook or run code later, outside the limits.
    const PROTECTED: [&str; 3] = [
        r"\.[cC][lL][aA][uU][dD][eE](/.*)?",
        r"\.[mM][cC][pP]\.[jJ][sS][oO][nN](/.*)?",
        r"\.[gG][iI][tT](/([hH][oO][oO][kK][sS]|[mM][oO][dD][uU][lL][eE][sS]|[wW][oO][rR][kK][tT][rR][eE][eE][sS]|[cC][oO][mM][mM][oO][nN][dD][iI][rR]|[cC][oO][nN][fF][iI][gG][^/]*)(/.*)?)?",
    ];

    /// The same names as `PROTECTED`, for a path relative to the workspace.
    fn is_protected(path: &Path) -> bool {
        let names: Vec<String> = path
            .iter()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .collect();
        names.iter().enumerate().any(|(i, name)| {
            let next = names.get(i + 1).map(String::as_str);
            match name.as_str() {
                ".claude" | ".mcp.json" => true,
                ".git" => next.is_none_or(|n| {
                    ["hooks", "modules", "worktrees", "commondir"].contains(&n)
                        || n.starts_with("config")
                }),
                _ => false,
            }
        })
    }

    unsafe extern "C" {
        fn proc_listpids(kind: u32, info: u32, buffer: *mut c_void, size: c_int) -> c_int;
        // Not in Apple's public headers. It is how a process's limits can be asked about from outside.
        fn sandbox_check(pid: c_int, operation: *const c_char, filter: c_int, ...) -> c_int;
        safe fn kill(pid: c_int, signal: c_int) -> c_int;
    }

    /// A service name that only this session's limits allow. Nothing registers it. Every process inherits its
    /// parent's limits and cannot drop them, so the name finds the ones that detached.
    fn mark(temp: &Path) -> Result<String, IsolationError> {
        Ok(format!("sentinel.session.{}", utf8(temp)?))
    }

    fn pids() -> Vec<c_int> {
        const PROC_ALL_PIDS: u32 = 1;
        let mut pids = vec![0; 1 << 16];
        let size = c_int::try_from(size_of_val(pids.as_slice())).unwrap_or(0);
        // SAFETY: the buffer is writable for `size` bytes, and the call returns how many it filled.
        let filled = unsafe { proc_listpids(PROC_ALL_PIDS, 0, pids.as_mut_ptr().cast(), size) };
        pids.truncate(usize::try_from(filled).unwrap_or(0) / size_of::<c_int>());
        // 0 and negative ids mean whole process groups to `kill`.
        pids.retain(|p| *p > 1);
        pids
    }

    pub(super) fn end_processes(temp: &Path) -> bool {
        const NAME: c_int = 2;
        const NO_REPORT: c_int = 0x4000_0000;
        const SIGKILL: c_int = 9;
        let Ok(name) = mark(temp) else { return false };
        // Processes with no limits, or loose ones, allow every name. Only this session's allow one and not both.
        let (Ok(ours), Ok(other)) = (CString::new(name.clone()), CString::new(name + ".other"))
        else {
            return false;
        };
        let answer = |pid: c_int, name: &CString| {
            // SAFETY: both strings end in NUL and outlive the call, and a name filter takes one string.
            unsafe {
                sandbox_check(
                    pid,
                    c"mach-lookup".as_ptr(),
                    NAME | NO_REPORT,
                    name.as_ptr(),
                )
            }
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        // Again until none is left: one may have started another during the pass.
        loop {
            let all = pids();
            let mut left = false;
            for &pid in &all {
                if answer(pid, &ours) == 0 && answer(pid, &other) == 1 {
                    left = true;
                    kill(pid, SIGKILL);
                }
            }
            if !left || Instant::now() > deadline {
                return !left && !all.is_empty();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn utf8(path: &Path) -> Result<&str, IsolationError> {
        path.to_str()
            .filter(|s| s.starts_with('/') && !s.chars().any(char::is_control))
            .ok_or(Unrepresentable)
    }

    /// A profile string. Only `\` and `"` are special; control characters were refused by the caller.
    fn quote(s: &str) -> String {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }

    fn literal(p: &Path) -> Result<String, IsolationError> {
        Ok(format!("(literal {})", quote(utf8(p)?)))
    }

    fn subpath(p: &Path) -> Result<String, IsolationError> {
        Ok(format!("(subpath {})", quote(utf8(p)?)))
    }

    fn regex(r: &str) -> String {
        format!("(regex {})", quote(r))
    }

    fn escape(c: char, out: &mut String) {
        if r".^$*+?()[]{}|\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }

    fn escaped(s: &str) -> String {
        let mut out = String::new();
        s.chars().for_each(|c| escape(c, &mut out));
        out
    }

    /// One path segment of a rule. `fold` (deny rules) matches ignoring ASCII case, and lets a non-ASCII run,
    /// with the letter it may combine with, match anything: the disk may spell it another way.
    fn segment(seg: &str, fold: bool, out: &mut String) {
        const ANY: &str = "[^/]*";
        let mut chars = seg.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '*' || (fold && (!c.is_ascii() || chars.peek().is_some_and(|n| !n.is_ascii())))
            {
                if !out.ends_with(ANY) {
                    out.push_str(ANY);
                }
            } else if fold && c.is_ascii_alphabetic() {
                out.push('[');
                out.push(c.to_ascii_lowercase());
                out.push(c.to_ascii_uppercase());
                out.push(']');
            } else {
                escape(c, out);
            }
        }
    }

    /// An anchored regex for `segs` below `root` (already escaped, empty for `/`). `**` is any depth.
    fn glob(root: &str, segs: &[&str], fold: bool) -> String {
        let mut out = format!("^{root}");
        for seg in segs {
            if *seg == "**" {
                out.push_str("(/[^/]*)*");
            } else {
                out.push('/');
                segment(seg, fold, &mut out);
            }
        }
        out.push('$');
        out
    }

    /// `path` with every link in it followed, though its end may not exist yet.
    fn real(path: &Path, links: u8) -> Result<PathBuf, IsolationError> {
        if let Ok(p) = path.canonicalize() {
            return Ok(p);
        }
        if let Ok(target) = fs::read_link(path) {
            let parent = path.parent().ok_or(Unrepresentable)?;
            let links = links.checked_sub(1).ok_or(Unrepresentable)?;
            return real(&parent.join(target), links);
        }
        match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) => Ok(real(parent, links)?.join(name)),
            _ => Ok(path.to_path_buf()),
        }
    }

    /// Every entry under `dir`, links not followed. A folder that cannot be listed could hide anything.
    fn walk(dir: &Path, visit: &mut impl FnMut(&Path, bool)) -> Result<(), IsolationError> {
        let mut todo = vec![dir.to_path_buf()];
        while let Some(dir) = todo.pop() {
            for entry in fs::read_dir(&dir).map_err(|_| Unrepresentable)? {
                let entry = entry.map_err(|_| Unrepresentable)?;
                let kind = entry.file_type().map_err(|_| Unrepresentable)?;
                let path = entry.path();
                visit(&path, kind.is_symlink());
                if kind.is_dir() {
                    todo.push(path);
                }
            }
        }
        Ok(())
    }

    struct Profile {
        text: String,
        /// Folders already held, so a large workspace does not repeat them past the argument size limit.
        pinned: HashSet<PathBuf>,
    }

    impl Profile {
        fn rule(&mut self, verb: &str, ops: &str, filter: &str) {
            // Writing to a `String` cannot fail.
            let _ = writeln!(self.text, "({verb} {ops} {filter})");
        }
        fn allow(&mut self, ops: &str, filter: &str) {
            self.rule("allow", ops, filter);
        }
        fn deny(&mut self, ops: &str, filter: &str) {
            self.rule("deny", ops, filter);
        }
        /// Renaming a folder above a closed path would take it out from under its rule.
        fn pin_ancestors(&mut self, path: &Path) -> Result<(), IsolationError> {
            for dir in path.ancestors().skip(1) {
                if !self.pinned.insert(dir.to_path_buf()) {
                    break;
                }
                self.deny("file-write-unlink", &literal(dir)?);
            }
            Ok(())
        }
    }

    /// No renaming of what `segs` names. A wildcard holds folders only, so files beside them can still be
    /// renamed and removed.
    fn pin_glob(p: &mut Profile, root: &str, segs: &[&str]) {
        let filter = regex(&glob(root, segs, true));
        if segs.iter().any(|s| s.contains('*')) {
            p.deny(
                "file-write-unlink",
                &format!("(require-all {filter} (vnode-type DIRECTORY))"),
            );
        } else {
            p.deny("file-write-unlink", &filter);
        }
    }

    fn file_rules(rules: &[PolicyRule]) -> impl Iterator<Item = &PolicyRule> {
        rules.iter().filter(|r| {
            r.enabled
                && matches!(
                    r.action_kind,
                    ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
                )
        })
    }

    /// The filter for what an allow or approval rule opens inside `root`, or `None` if it opens nothing.
    fn opened(rule: &PolicyRule, root: &Path) -> Result<Option<String>, IsolationError> {
        let pattern = rule.resource.as_str();
        if !valid_rule_pattern(rule.action_kind, rule.effect, pattern) {
            return Ok(None);
        }
        let (base, tree) = match pattern.strip_suffix("/**") {
            Some(base) if !base.contains('*') => (base, true),
            _ => (pattern, false),
        };
        if base.contains('*') {
            let segs: Vec<&str> = pattern[1..].split('/').collect();
            return Ok(Some(format!(
                "(require-all {} {})",
                subpath(root)?,
                regex(&glob("", &segs, false))
            )));
        }
        let base = Path::new(if base.is_empty() { "/" } else { base });
        Ok(if base.starts_with(root) {
            Some(if tree { subpath(base)? } else { literal(base)? })
        } else if tree && root.starts_with(base) {
            Some(subpath(root)?)
        } else {
            None
        })
    }

    /// Writes the lines that keep a deny rule's paths closed, whatever renames or links are tried.
    fn close(
        p: &mut Profile,
        rule: &PolicyRule,
        root: &Path,
        writable: &[&Path],
        links: &[PathBuf],
    ) -> Result<(), IsolationError> {
        let pattern = rule.resource.as_str();
        if !valid_rule_pattern(rule.action_kind, Effect::Deny, pattern) {
            return Err(Unrepresentable);
        }
        // A read deny also closes writing: a rename or a new link would get around it.
        let ops = match rule.action_kind {
            ActionKind::FileRead => format!("file-read* {NO_WRITE}"),
            ActionKind::FileWrite => NO_WRITE.to_owned(),
            _ => "file-write-unlink".to_owned(),
        };
        let ops = ops.as_str();
        let segs: Vec<&str> = pattern[1..].split('/').collect();
        let literal_len = segs.iter().take_while(|s| !s.contains('*')).count();

        // The rule as written, and with the links in its fixed part followed.
        let fixed = PathBuf::from(format!("/{}", segs[..literal_len].join("/")));
        let resolved = real(&fixed, 40)?;
        let mut spellings = vec![segs.clone()];
        if resolved != fixed {
            let mut other: Vec<&str> = utf8(&resolved)?[1..].split('/').collect();
            other.extend(&segs[literal_len..]);
            spellings.push(other);
        }
        for segs in &spellings {
            p.deny(ops, &regex(&glob("", segs, true)));
            for end in 1..segs.len() {
                if segs[end - 1] != "**" {
                    pin_glob(p, "", &segs[..end]);
                }
            }
        }

        // A folder that is not there yet could be moved into place with the denied file already in it.
        if rule.action_kind != ActionKind::FileDelete {
            let literal_len = literal_len.min(segs.len() - 1);
            for end in 1..=literal_len {
                let dir = format!("/{}", segs[..end].join("/"));
                if Path::new(&dir).symlink_metadata().is_err() {
                    p.deny("file-write-create", &regex(&glob("", &segs[..end], true)));
                }
            }
        }

        // `a/**/name`: moving a folder out from under `a` must not free the files in it.
        if let Some(first) = segs.iter().position(|s| *s == "**")
            && first + 1 < segs.len()
        {
            let tail = &segs[first + 1..];
            let named = tail.iter().any(|s| s.chars().any(|c| c != '*'));
            let root_len = root.components().count() - 1;
            if named && first <= root_len {
                // shortcut: the name is closed at any depth of every writable place, which is wider than the
                // rule; narrow it if a contract needs `a/**/name` and another `name` open.
                for place in writable {
                    let place = escaped(utf8(place)?);
                    let mut any = vec!["**"];
                    any.extend(tail);
                    p.deny(ops, &regex(&glob(&place, &any, true)));
                    for end in 2..any.len() {
                        if any[end - 1] != "**" {
                            pin_glob(p, &place, &any[..end]);
                        }
                    }
                }
            } else {
                let mut below = segs[..first].to_vec();
                below.push("**");
                p.deny(
                    "file-write-unlink",
                    &format!(
                        "(require-all {} (vnode-type DIRECTORY))",
                        regex(&glob("", &below, true))
                    ),
                );
            }
        }

        // A link whose own name matches the rule, or its first segments: what the rule names through it is
        // closed where it really is.
        for link in links {
            let Some(name) = link.to_str() else { continue };
            for end in 1..=segs.len() {
                let prefix = format!("/{}", segs[..end].join("/"));
                if !matches_folded(rule.action_kind, &prefix, name) {
                    continue;
                }
                let target = real(link, 40)?;
                // Already closed by the rule as written, as with links between packages.
                if matches_folded(rule.action_kind, &prefix, utf8(&target)?) {
                    continue;
                }
                let mut rest = segs[end..].to_vec();
                if segs[end - 1] == "**" && !rest.is_empty() {
                    rest.insert(0, "**");
                }
                let filter = if !rest.is_empty() {
                    regex(&glob(&escaped(utf8(&target)?), &rest, true))
                } else if segs[end - 1] == "**" {
                    subpath(&target)?
                } else {
                    literal(&target)?
                };
                p.deny(ops, &filter);
                p.pin_ancestors(&target)?;
            }
        }
        Ok(())
    }

    // xcode-select can also point at an arbitrary directory. Only trust a
    // canonical Xcode bundle directly under /Applications, including CI versions.
    fn xcode_bundle(path: &Path) -> Option<&Path> {
        // xcrun also loads SharedFrameworks beside Developer. Scope both
        // read access and the write denial to the selected bundle only.
        let bundle = path.parent()?.parent()?;
        (bundle.parent() == Some(Path::new("/Applications"))
            && bundle
                .file_name()
                .and_then(|v| v.to_str())
                .is_some_and(|v| v.starts_with("Xcode") && v.ends_with(".app"))
            && path.ends_with("Contents/Developer"))
        .then_some(bundle)
    }

    fn active_xcode() -> Option<PathBuf> {
        let output = std::process::Command::new("/usr/bin/xcode-select")
            .env_clear()
            .arg("-p")
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let path = Path::new(std::str::from_utf8(&output.stdout).ok()?.trim_end())
            .canonicalize()
            .ok()?;
        xcode_bundle(&path).map(Path::to_path_buf)
    }

    #[test]
    fn only_selected_xcode_layout_is_eligible() {
        for name in ["Xcode", "Xcode_26.6"] {
            let app = PathBuf::from(format!("/Applications/{name}.app"));
            let selected = app.join("Contents/Developer");
            let allowed = xcode_bundle(&selected).unwrap();
            assert_eq!(allowed, app);
            assert!(app.join("Contents/SharedFrameworks").starts_with(allowed));
            assert!(!Path::new("/Applications/Other.app").starts_with(allowed));
        }
        for path in [
            "/Applications",
            "/Users/me/Xcode.app/Contents/Developer",
            "/Applications/Xcode.app/Contents",
            "/Applications/Other.app/Contents/Developer",
        ] {
            assert!(xcode_bundle(Path::new(path)).is_none());
        }
    }

    pub(super) fn profile(limits: &Isolation) -> Result<String, IsolationError> {
        let canonical = |p: &Path| {
            utf8(p)?;
            p.canonicalize().map_err(|_| Unrepresentable)
        };
        let root = limits.workspace.root();
        utf8(root)?;
        let home = canonical(limits.home)?;
        let temp = canonical(limits.temp_dir)?;
        if home.starts_with(&temp) || root.starts_with(&temp) {
            return Err(Unrepresentable);
        }
        let claude = real(&home.join(".claude"), 40)?;
        let mut p = Profile {
            text: HEADER.to_owned(),
            pinned: HashSet::new(),
        };
        p.allow(
            "mach-lookup",
            &format!("(global-name {})", quote(&mark(&temp)?)),
        );

        let xcode = active_xcode();
        if let Some(dir) = &xcode {
            p.allow("file-read*", &subpath(dir)?);
        }
        for item in limits.readable {
            let target = canonical(item)?;
            let filter = if target.is_dir() { subpath } else { literal };
            p.allow("file-read*", &filter(item)?);
            p.allow("file-read*", &filter(&target)?);
        }

        // The agent's own state.
        let json = format!("^{}/\\.claude\\.json", escaped(utf8(&home)?));
        p.allow("file-read*", &subpath(&claude)?);
        p.allow("file-read*", &regex(&json));
        for dir in [".local/share/claude", "Library/Keychains", ".config/git"] {
            p.allow("file-read*", &subpath(&home.join(dir))?);
        }
        p.allow("file-read*", &literal(&home.join(".gitconfig"))?);

        // The contract.
        let contract = limits.contract;
        if contract.status == ContractStatus::Active {
            let open = file_rules(&contract.rules)
                .filter(|r| r.contract_id == contract.id && r.effect != Effect::Deny);
            let (mut deletes, mut reads, mut writes) = (Vec::new(), String::new(), Vec::new());
            for rule in open {
                let Some(filter) = opened(rule, root)? else {
                    continue;
                };
                match rule.action_kind {
                    ActionKind::FileRead => {
                        p.allow("file-read*", &filter);
                        reads.push_str(&filter);
                    }
                    ActionKind::FileWrite => {
                        p.allow(WRITE, &filter);
                        writes.push(filter);
                    }
                    _ => deletes.push(filter),
                }
            }
            if !reads.is_empty() {
                deletes.extend(writes.iter().map(|filter| {
                    format!(
                        "(require-all {filter} (require-any {reads}) (vnode-type REGULAR-FILE))"
                    )
                }));
            }
            for filter in deletes {
                p.allow("file-write-unlink", &filter);
            }
        }

        // The agent's own state and temporary folder.
        for dir in STATE_DIRS {
            p.allow("file-write*", &subpath(&claude.join(dir))?);
        }
        for file in STATE_FILES {
            p.allow("file-write*", &literal(&claude.join(file))?);
        }
        // Only this workspace's transcripts, named as Claude Code names them.
        let slug: String = utf8(root)?
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let project = claude.join("projects").join(slug);
        p.allow("file-write*", &subpath(&project)?);
        p.allow("file-read* file-write*", &subpath(&temp)?);

        // The only ways out.
        p.allow(
            "network-outbound",
            &format!("(remote tcp \"localhost:{}\")", limits.proxy_port),
        );
        let socket = real(limits.hook_socket, 40)?;
        p.allow(
            "network-outbound",
            &format!(
                "(remote unix-socket (path-literal {}))",
                quote(utf8(&socket)?)
            ),
        );

        // Deny lines from here on: they win over everything above.
        let mut links = Vec::new();
        let mut protected = Vec::new();
        walk(root, &mut |path, is_link| {
            let named = path.file_name().is_some_and(|n| {
                [".claude", ".mcp.json", ".git"]
                    .iter()
                    .any(|p| n.eq_ignore_ascii_case(p))
            });
            if named {
                protected.push(path.to_path_buf());
            }
            if is_link {
                links.push(path.to_path_buf());
            }
        })?;

        let writable = [root, temp.as_path(), claude.as_path()];
        for rule in file_rules(&contract.rules).filter(|r| r.effect == Effect::Deny) {
            close(&mut p, rule, root, &writable, &links)?;
        }

        let ws = escaped(utf8(root)?);
        for name in PROTECTED {
            p.deny(NO_WRITE, &regex(&format!("^{ws}(/.*)?/{name}$")));
        }
        // What the protected names link to, and the folders above the ones that are there.
        for path in &protected {
            p.pin_ancestors(path)?;
        }
        let in_root = [
            ".claude",
            ".claude/settings.json",
            ".claude/settings.local.json",
            ".mcp.json",
            ".git/hooks",
            ".git/config",
        ]
        .map(|n| root.join(n));
        let in_home = [
            ".claude/settings.json",
            ".claude/settings.local.json",
            ".claude/CLAUDE.md",
        ]
        .map(|n| home.join(n));
        // A `.git` file names the real repository folder, whose config and hooks git will run.
        for dot_git in protected.iter().filter(|p| p.is_file()) {
            if !dot_git
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(".git"))
            {
                continue;
            }
            let text = fs::read_to_string(dot_git).map_err(|_| Unrepresentable)?;
            if let (Some(dir), Some(parent)) = (text.strip_prefix("gitdir:"), dot_git.parent()) {
                let target = real(&parent.join(dir.trim()), 40)?;
                p.deny(NO_WRITE, &subpath(&target)?);
                p.pin_ancestors(&target)?;
            }
        }
        // What is really there is covered above; only a link needs its target closed, also one inside.
        let linked = links
            .iter()
            .filter(|l| l.strip_prefix(root).is_ok_and(is_protected));
        for path in in_root.iter().chain(&in_home).chain(linked) {
            // Writing through a dangling link would make the file it names.
            if (path.exists() || path.is_symlink())
                && let Ok(target) = real(path, 40)
            {
                p.deny(NO_WRITE, &subpath(&target)?);
                p.pin_ancestors(&target)?;
            }
        }

        // What runs outside the limits, or is trusted by it, is never writable.
        for path in limits.readable {
            let target = canonical(path)?;
            p.deny(NO_WRITE, &subpath(&target)?);
            p.pin_ancestors(&target)?;
        }
        p.deny(NO_WRITE, &literal(&socket)?);
        p.pin_ancestors(&socket)?;
        p.deny(NO_WRITE, &regex(&json));
        // Later sessions source these scripts, and read memory as instructions.
        p.deny(
            NO_WRITE,
            &regex(&format!(
                "^{}/session-env/.*\\.sh$",
                escaped(utf8(&claude)?)
            )),
        );
        p.deny(NO_WRITE, &subpath(&project.join("memory"))?);
        p.deny(
            "file-read*",
            &literal(&home.join(".config/git/credentials"))?,
        );
        if let Some(dir) = xcode {
            p.deny(NO_WRITE, &subpath(&dir)?);
        }
        Ok(p.text)
    }
}
