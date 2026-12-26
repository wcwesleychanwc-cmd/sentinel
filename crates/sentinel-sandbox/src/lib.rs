//! Workspace boundary: turns raw tool-call resources into the `normalizedResource` strings the
//! policy evaluator decides on. Every failure is an error, and the caller must deny (fail closed).
//! Error text never echoes the input, so raw paths and command lines stay out of logs.
//!
//! The output syntax mirrors `sentinel-policy` `valid_resource`. Examples it accepts:
//! `/ws/src/main.rs`, `example.com:443`, `git`. Examples it rejects: `/ws/../etc`, `example.com`
//! (no port), `rm;ls`.

use std::collections::VecDeque;
use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use sentinel_types::ActionKind;

mod env;
mod isolation;
mod proxy;
pub use env::{EnvError, ScrubbedEnv, scrub_env};
pub use isolation::{Isolation, IsolationError, end_processes, isolated_argv};
pub use proxy::EgressProxy;

const MAX_RESOURCE_BYTES: usize = 4096;
const MAX_HOST_BYTES: usize = 253;
const MAX_LABEL_BYTES: usize = 63;
const MAX_NAME_BYTES: usize = 255;
/// Symlinks followed while collecting aliases; the kernel's own limit is about this.
const MAX_LINKS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NormalizeError {
    NotAbsolute,
    OutsideWorkspace,
    Malformed,
    /// A filesystem check failed, or hit a dangling symlink. Unknown means deny.
    Io,
    /// No normalizer for this action kind in this build.
    Unsupported,
    /// Native Windows has no path enforcement in this build.
    UnsupportedPlatform,
}

impl fmt::Display for NormalizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotAbsolute => "path is not absolute",
            Self::OutsideWorkspace => "path resolves outside the workspace",
            Self::Malformed => "resource is malformed",
            Self::Io => "filesystem check failed",
            Self::Unsupported => "action kind has no normalizer",
            Self::UnsupportedPlatform => "platform has no path enforcement",
        })
    }
}

impl std::error::Error for NormalizeError {}

/// Unicode format (Cf) characters. Same set as the evaluator.
fn is_format_char(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{8E2}'
        | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
        | '\u{FFF9}'..='\u{FFFB}' | '\u{110BD}' | '\u{110CD}' | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}

/// Characters the evaluator forbids in a file resource, plus `\` and a leading `~` (never expanded here).
fn clean_path_text(s: &str) -> bool {
    s.len() <= MAX_RESOURCE_BYTES
        && !s.is_empty()
        && !s.starts_with('~')
        && !s.starts_with(char::is_whitespace)
        && !s.ends_with(char::is_whitespace)
        && !s
            .chars()
            .any(|c| c.is_control() || is_format_char(c) || "\\?[]{}*".contains(c))
}

/// The evaluator's file syntax: absolute, no empty, `.` or `..` segments.
fn valid_abs(s: &str) -> bool {
    clean_path_text(s)
        && match s.strip_prefix('/') {
            Some("") => true,
            Some(rest) => rest
                .split('/')
                .all(|seg| !seg.is_empty() && seg != "." && seg != ".."),
            None => false,
        }
}

fn segments(p: &str) -> impl DoubleEndedIterator<Item = &str> {
    p.split('/').filter(|s| !s.is_empty() && *s != ".")
}

/// `..` collapsed as text, the way Claude Code's Grep and Glob read a path.
fn collapse(p: &str) -> String {
    let mut out = Vec::new();
    for seg in segments(p) {
        if seg == ".." {
            out.pop();
        } else {
            out.push(seg);
        }
    }
    format!("/{}", out.join("/"))
}

/// `requested` as written, below `cwd` when it is relative. Nothing is resolved.
fn join(requested: &str, cwd: &str) -> String {
    if requested.starts_with('/') {
        requested.to_string()
    } else {
        format!("{}/{requested}", cwd.trim_end_matches('/'))
    }
}

/// The directory the agent may touch. `root` is canonical.
#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    /// Canonicalizes `root`, which must exist and be absolute. Fails on Windows: native Windows is
    /// unsupported for enforcement (docs/architecture/os-isolation.md), so every path check fails closed.
    pub fn new(root: impl AsRef<Path>) -> Result<Self, NormalizeError> {
        if cfg!(windows) {
            return Err(NormalizeError::UnsupportedPlatform);
        }
        let root = root.as_ref();
        if !root.is_absolute() {
            return Err(NormalizeError::NotAbsolute);
        }
        let root = root.canonicalize().map_err(|_| NormalizeError::Io)?;
        Ok(Self { root })
    }

    /// The canonical root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolves `p` (absolute, lexically clean) through symlinks to a canonical path that need not
    /// fully exist: the longest existing prefix is canonicalized and the rest is appended.
    fn resolve(&self, p: &str) -> Result<PathBuf, NormalizeError> {
        if !clean_path_text(p) {
            return Err(NormalizeError::Malformed);
        }
        if !p.starts_with('/') {
            return Err(NormalizeError::NotAbsolute);
        }
        let segs: Vec<&str> = segments(p).collect();
        for k in (0..=segs.len()).rev() {
            let prefix = format!("/{}", segs[..k].join("/"));
            match Path::new(&prefix).canonicalize() {
                Ok(mut canon) => {
                    let rest = &segs[k..];
                    if rest.contains(&"..") {
                        return Err(NormalizeError::Malformed);
                    }
                    canon.extend(rest);
                    return Ok(canon);
                }
                Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                    // A dangling symlink is NotFound too, but creating through it escapes.
                    if std::fs::symlink_metadata(&prefix).is_ok() {
                        return Err(NormalizeError::Io);
                    }
                }
                Err(_) => return Err(NormalizeError::Io),
            }
        }
        Err(NormalizeError::Io)
    }

    fn resolve_inside(&self, p: &str) -> Result<PathBuf, NormalizeError> {
        let resolved = self.resolve(p)?;
        if resolved.starts_with(&self.root) {
            Ok(resolved)
        } else {
            Err(NormalizeError::OutsideWorkspace)
        }
    }

    /// True if `normalized` (from `normalize_file`) is in a `.claude` directory below the root, or in whatever the
    /// root's `.claude` or its settings files link to. The hook is registered there, so a write could turn it off.
    pub fn is_agent_settings(&self, normalized: &str) -> bool {
        let path = Path::new(normalized);
        let named = path.strip_prefix(&self.root).is_ok_and(|rel| {
            rel.components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case(".claude"))
        });
        named
            || [
                ".claude",
                ".claude/settings.json",
                ".claude/settings.local.json",
            ]
            .iter()
            .filter_map(|p| self.root.join(p).canonicalize().ok())
            .any(|target| path.starts_with(target))
    }

    /// Normalizes a file path for `normalizedResource`. Relative paths resolve against `cwd`,
    /// which must be absolute and inside the workspace. `~` is not expanded. A path with `..`
    /// must resolve the same whether `..` follows symlinks or is collapsed as text first: tools
    /// differ, so a path that means two places is `Malformed`.
    ///
    /// shortcut: this is a check at one moment. A symlink swapped in after it (TOCTOU) defeats
    /// it. OS-level enforcement (P4-D1-02) is the real boundary. Upgrade when that lands.
    pub fn normalize_file(&self, requested: &str, cwd: &str) -> Result<String, NormalizeError> {
        if !clean_path_text(requested) {
            return Err(NormalizeError::Malformed);
        }
        let full = if requested.starts_with('/') {
            requested.to_string()
        } else {
            let base = self.resolve_inside(cwd)?;
            let base = base.to_str().ok_or(NormalizeError::Malformed)?;
            format!("{}/{requested}", base.trim_end_matches('/'))
        };
        let out = self.resolve_inside(&full)?;
        let raw = join(requested, cwd);
        if segments(&raw).any(|s| s == "..")
            && !self.resolve(&collapse(&raw)).is_ok_and(|p| p == out)
        {
            return Err(NormalizeError::Malformed);
        }
        let out = out.to_str().ok_or(NormalizeError::Malformed)?;
        if valid_abs(out) {
            Ok(out.to_string())
        } else {
            Err(NormalizeError::Malformed)
        }
    }

    /// Every other name `requested` passes through: the path as it reads at each symlink on the way.
    /// `normalize_file` returns only the target, so a rule that names a link needs these too.
    /// Only names below the root are returned. One the evaluator cannot read is an error.
    pub fn aliases(&self, requested: &str, cwd: &str) -> Result<Vec<String>, NormalizeError> {
        let normalized = self.normalize_file(requested, cwd)?;
        let raw = join(requested, cwd);
        let mut out = Vec::new();
        self.walk(&raw, &mut out)?;
        if segments(&raw).any(|s| s == "..") {
            self.walk(&collapse(&raw), &mut out)?;
        }
        out.retain(|a| *a != normalized);
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// Follows `path` one segment at a time, keeping `current` canonical.
    fn walk(&self, path: &str, out: &mut Vec<String>) -> Result<(), NormalizeError> {
        let mut rest: VecDeque<String> = segments(path).map(str::to_owned).collect();
        let (mut current, mut links) = (PathBuf::from("/"), 0);
        while let Some(seg) = rest.pop_front() {
            if seg == ".." {
                current.pop();
                continue;
            }
            let next = current.join(&seg);
            match std::fs::symlink_metadata(&next) {
                Ok(m) if m.is_symlink() => {
                    links += 1;
                    if links > MAX_LINKS {
                        return Err(NormalizeError::Io);
                    }
                    let mut alias = next.clone();
                    alias.extend(&rest);
                    // A rule cannot spell a name with `..` in it, so judge what it collapses to.
                    let alias = collapse(alias.to_str().ok_or(NormalizeError::Malformed)?);
                    if Path::new(&alias).starts_with(&self.root) {
                        if !valid_abs(&alias) {
                            return Err(NormalizeError::Malformed);
                        }
                        out.push(alias);
                    }
                    let target = std::fs::read_link(&next).map_err(|_| NormalizeError::Io)?;
                    let target = target.to_str().ok_or(NormalizeError::Malformed)?;
                    if target.starts_with('/') {
                        current = PathBuf::from("/");
                    }
                    for s in segments(target).rev() {
                        rest.push_front(s.to_owned());
                    }
                }
                // Canonical spelling, so a case variant of the root still counts as inside it.
                Ok(_) => current = next.canonicalize().map_err(|_| NormalizeError::Io)?,
                // Nothing below here exists, so there is no further link.
                Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                    break;
                }
                Err(_) => return Err(NormalizeError::Io),
            }
        }
        Ok(())
    }
}

/// Lowercase `host:port`. Only DNS names and canonical dotted-quad IPv4 are accepted.
/// IPv6 literals and non-ASCII hosts are rejected (no IDNA in this build).
pub fn normalize_network(
    host_port: &str,
    default_port: Option<u16>,
) -> Result<String, NormalizeError> {
    use NormalizeError::Malformed;
    if !host_port.is_ascii() || host_port.starts_with('[') || host_port.matches(':').count() > 1 {
        return Err(Malformed);
    }
    let (host, port) = match host_port.split_once(':') {
        Some((h, p)) => {
            let canonical = p.bytes().all(|b| b.is_ascii_digit()) && !p.starts_with('0');
            match p.parse::<u16>() {
                Ok(n) if canonical => (h, n),
                _ => return Err(Malformed),
            }
        }
        None => match default_port {
            Some(n) if n != 0 => (host_port, n),
            _ => return Err(Malformed),
        },
    };
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    let label_ok = |l: &str| {
        (1..=MAX_LABEL_BYTES).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if host.len() > MAX_HOST_BYTES || !host.split('.').all(label_ok) {
        return Err(Malformed);
    }
    // A last label starting with a digit can be read as an IPv4 form (`127.1`, `2130706433`).
    // Only a canonical dotted quad is allowed.
    if host
        .rsplit('.')
        .next()
        .is_some_and(|l| l.starts_with(|c: char| c.is_ascii_digit()))
    {
        let octets: Vec<&str> = host.split('.').collect();
        let quad = octets.len() == 4
            && octets.iter().all(|o| {
                o.bytes().all(|b| b.is_ascii_digit())
                    && (*o == "0" || !o.starts_with('0'))
                    && o.parse::<u8>().is_ok()
            });
        if !quad {
            return Err(Malformed);
        }
    }
    Ok(format!("{host}:{port}"))
}

/// Program name only: the first space/tab-separated token, unchanged. Arguments are ignored on
/// purpose, because rules match the program name. The whole line must be one simple command:
/// chaining, substitution, redirection, escapes and other whitespace are rejected, so the token
/// is the only program that runs.
pub fn normalize_shell(command_line_or_program: &str) -> Result<String, NormalizeError> {
    const META: [char; 12] = [
        ';', '&', '|', '`', '$', '(', ')', '<', '>', '\n', '\r', '\\',
    ];
    let s = command_line_or_program;
    // Control and format characters would disguise the command on the approval card.
    if s.contains(META)
        || s.chars().any(|c| {
            c != ' ' && c != '\t' && (c.is_whitespace() || c.is_control() || is_format_char(c))
        })
    {
        return Err(NormalizeError::Malformed);
    }
    let token = s.split([' ', '\t']).find(|t| !t.is_empty()).unwrap_or("");
    let ok = (1..=MAX_NAME_BYTES).contains(&token.len())
        && !token.contains(['/', '\'', '"', '='])
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        && token != "."
        && token != "..";
    if ok {
        Ok(token.to_string())
    } else {
        Err(NormalizeError::Malformed)
    }
}

/// What a normalizer needs beyond the raw string.
#[derive(Debug, Clone)]
pub struct Context {
    pub workspace: Workspace,
    pub cwd: String,
}

/// Dispatch by action kind. MCP and secret names need no path or host handling and are not
/// normalized here: they return `Unsupported`, so a caller cannot get a string by accident.
pub fn normalize(kind: ActionKind, raw: &str, ctx: &Context) -> Result<String, NormalizeError> {
    match kind {
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete => {
            ctx.workspace.normalize_file(raw, &ctx.cwd)
        }
        ActionKind::NetworkConnect => normalize_network(raw, None),
        ActionKind::ShellExec => normalize_shell(raw),
        ActionKind::McpCall | ActionKind::SecretAccess => Err(NormalizeError::Unsupported),
    }
}
