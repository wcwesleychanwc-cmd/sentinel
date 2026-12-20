//! Resource syntax and matching: the single grammar, also used by `sentinel-contracts`. Byte-exact and
//! case-sensitive, except `matches_folded`. A pattern or resource that fails `check_pattern` or
//! `check_resource` (or `valid_pattern` or `valid_resource`) is malformed, and the caller must fail closed.

use sentinel_types::ActionKind;
use unicode_normalization::UnicodeNormalization;

pub const MAX_RESOURCE_BYTES: usize = 4096;
pub const MAX_HOST_BYTES: usize = 253;
pub const MAX_LABEL_BYTES: usize = 63;
/// Program and secret names.
pub const MAX_NAME_BYTES: usize = 255;
pub const MAX_MCP_PART_BYTES: usize = 128;

/// Why a pattern or resource is malformed. Never carries the input itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternError {
    Empty,
    TooLong,
    Control,
    FormatChar,
    Whitespace,
    NotAbsolute,
    /// A bare `/` as a pattern.
    PathRoot,
    EmptySegment,
    DotSegment,
    SegmentChars,
    Ipv6,
    HostTooLong,
    WildcardLabels,
    /// A wildcard over a numeric last label, such as `*.0.1`.
    WildcardNumeric,
    HostLabels,
    Port,
    /// A request resource without a port.
    PortRequired,
    Program,
    Mcp,
    Secret,
}

/// Unicode format (Cf) characters are invisible and can disguise names (bidi overrides, zero-width).
pub fn is_format_char(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{8E2}'
        | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
        | '\u{FFF9}'..='\u{FFFB}' | '\u{110BD}' | '\u{110CD}' | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
}

/// 1 to `max` ASCII letters, digits or `extra` bytes, and not `.` or `..`.
fn token(s: &str, max: usize, extra: &[u8]) -> bool {
    (1..=max).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
        && s != "."
        && s != ".."
}

/// Lowercase labels of 1 to 63 bytes: `a-z`, `0-9` and `-`, with no leading or trailing `-`.
fn labels_ok(s: &str) -> bool {
    s.split('.').all(|l| {
        (1..=MAX_LABEL_BYTES).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// Checks `host[:port]` and returns `(wildcard, host without "*.", port)`. A wildcard (patterns only)
/// needs at least two labels and a last label that is not all digits, so wildcards over IP addresses
/// are rejected. Leading zeros in a port are rejected so that equal ports are always equal strings.
/// A request must name a port.
fn net(s: &str, wildcard: bool) -> Result<(bool, &str, Option<u16>), PatternError> {
    if s.matches(':').count() > 1 || s.contains(['[', ']']) {
        return Err(PatternError::Ipv6);
    }
    let (h, p) = match s.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (s, None),
    };
    if h.len() > MAX_HOST_BYTES {
        return Err(PatternError::HostTooLong);
    }
    let (wild, h) = match h.strip_prefix("*.").filter(|_| wildcard) {
        Some(rest) if !rest.contains('.') => return Err(PatternError::WildcardLabels),
        Some(rest) => (true, rest),
        None => (false, h),
    };
    if !labels_ok(h) {
        return Err(PatternError::HostLabels);
    }
    if wild
        && h.rsplit('.')
            .next()
            .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(PatternError::WildcardNumeric);
    }
    let port = match p {
        Some(p) => match p.parse::<u16>() {
            Ok(n) if p.bytes().all(|b| b.is_ascii_digit()) && !p.starts_with('0') => Some(n),
            _ => return Err(PatternError::Port),
        },
        None if !wildcard => return Err(PatternError::PortRequired),
        None => None,
    };
    Ok((wild, h, port))
}

/// `server/tool`, or `server/*` when `wild` is allowed.
fn mcp(s: &str, wild: bool) -> bool {
    match s.split_once('/') {
        Some((server, tool)) => {
            token(server, MAX_MCP_PART_BYTES, b"_-")
                && ((wild && tool == "*") || token(tool, MAX_MCP_PART_BYTES, b"_.-"))
        }
        None => false,
    }
}

/// Is `s` a well-formed rule pattern for `kind`?
pub fn valid_pattern(kind: ActionKind, s: &str) -> bool {
    check_pattern(kind, s).is_ok()
}

/// Is `s` a well-formed request resource for `kind`?
pub fn valid_resource(kind: ActionKind, s: &str) -> bool {
    check_resource(kind, s).is_ok()
}

/// `valid_pattern` with the reason for rejection.
pub fn check_pattern(kind: ActionKind, s: &str) -> Result<(), PatternError> {
    check(kind, s, true)
}

/// `valid_resource` with the reason for rejection.
pub fn check_resource(kind: ActionKind, s: &str) -> Result<(), PatternError> {
    check(kind, s, false)
}

// shortcut: Windows-native paths unsupported; add when windows_native enforcement lands (P4)
fn file_path(s: &str, wildcard: bool) -> Result<(), PatternError> {
    let base = match (wildcard, s.strip_suffix("/**")) {
        // `//**` has an empty segment.
        (true, Some("/")) => return Err(PatternError::EmptySegment),
        // `/**` covers the whole tree.
        (true, Some("")) => return Ok(()),
        // `/ws/**` covers a directory and its subtree.
        (true, Some(b)) => b,
        // A bare `/` is rejected as a pattern but is valid as a request resource.
        (true, None) if s == "/" => return Err(PatternError::PathRoot),
        // An exact path. A request resource ending in `/**` fails the wildcard check below.
        _ => s,
    };
    let rest = base.strip_prefix('/').ok_or(PatternError::NotAbsolute)?;
    if rest.is_empty() {
        return Ok(());
    }
    for seg in rest.split('/') {
        if seg.is_empty() {
            return Err(PatternError::EmptySegment);
        }
        if seg == "." || seg == ".." {
            return Err(PatternError::DotSegment);
        }
        if seg.contains(['*', '?', '[', ']', '{', '}', '\\']) {
            return Err(PatternError::SegmentChars);
        }
    }
    Ok(())
}

fn check(kind: ActionKind, s: &str, wildcard: bool) -> Result<(), PatternError> {
    // Checked for every kind. Control characters include NUL.
    if s.is_empty() {
        return Err(PatternError::Empty);
    }
    if s.len() > MAX_RESOURCE_BYTES {
        return Err(PatternError::TooLong);
    }
    if s.chars().any(char::is_control) {
        return Err(PatternError::Control);
    }
    if s.chars().any(is_format_char) {
        return Err(PatternError::FormatChar);
    }
    if s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace) {
        return Err(PatternError::Whitespace);
    }
    let ok = |b: bool, e| if b { Ok(()) } else { Err(e) };
    match kind {
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete => {
            file_path(s, wildcard)
        }
        ActionKind::NetworkConnect => net(s, wildcard).map(|_| ()),
        ActionKind::ShellExec => ok(token(s, MAX_NAME_BYTES, b"._+-"), PatternError::Program),
        ActionKind::McpCall => ok(mcp(s, wildcard), PatternError::Mcp),
        ActionKind::SecretAccess => ok(token(s, MAX_NAME_BYTES, b"_.-"), PatternError::Secret),
    }
}

fn fold(s: &str) -> String {
    s.nfc().collect::<String>().to_lowercase().nfc().collect()
}

/// `matches`, or for files a match after NFC and lowercase folding of both sides (case-insensitive
/// filesystems). Only for deny and approval rules: it is never narrower than `matches`.
pub fn matches_folded(kind: ActionKind, pattern: &str, resource: &str) -> bool {
    matches(kind, pattern, resource)
        || (matches!(
            kind,
            ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
        ) && matches(kind, &fold(pattern), &fold(resource)))
}

/// Does a valid file `pattern` lie strictly under `resource`, compared folded like deny rules?
/// For Glob/Grep, whose resource is a search root: a deny or approval rule below the root must hit.
/// A plain file whose path is a prefix of a rule would be over-denied, but no regular file is a
/// directory, so that cannot happen.
pub fn covers_descendant(pattern: &str, resource: &str) -> bool {
    if !valid_pattern(ActionKind::FileRead, pattern)
        || !valid_resource(ActionKind::FileRead, resource)
    {
        return false;
    }
    let base = pattern.strip_suffix("/**").unwrap_or(pattern);
    resource == "/" || fold(base).starts_with(&format!("{}/", fold(resource)))
}

/// Does a valid `pattern` match a valid `resource`? Malformed input never matches.
pub fn matches(kind: ActionKind, pattern: &str, resource: &str) -> bool {
    if !valid_pattern(kind, pattern) || !valid_resource(kind, resource) {
        return false;
    }
    match kind {
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete => {
            match pattern.strip_suffix("/**") {
                Some("") => true,
                Some(base) => resource
                    .strip_prefix(base)
                    .is_some_and(|r| r.is_empty() || r.starts_with('/')),
                None => pattern == resource,
            }
        }
        ActionKind::NetworkConnect => {
            let (Ok((wild, ph, pp)), Ok((_, rh, rp))) = (net(pattern, true), net(resource, false))
            else {
                return false;
            };
            let host_ok = if wild {
                rh.strip_suffix(ph).is_some_and(|p| p.ends_with('.'))
            } else {
                ph == rh
            };
            host_ok && pp.is_none_or(|p| rp == Some(p))
        }
        ActionKind::McpCall => match pattern.strip_suffix("/*") {
            Some(server) => resource
                .strip_prefix(server)
                .is_some_and(|t| t.starts_with('/')),
            None => pattern == resource,
        },
        ActionKind::ShellExec | ActionKind::SecretAccess => pattern == resource,
    }
}
