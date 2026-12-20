//! Resource syntax and matching. Byte-exact and case-sensitive, except `matches_folded`. A pattern or resource that fails
//! `valid_pattern` or `valid_resource` is malformed, and the caller must fail closed. The limits
//! mirror the contracts validator (`sentinel-contracts`), which this crate does not depend on.

use sentinel_types::ActionKind;
use unicode_normalization::UnicodeNormalization;

const MAX_RESOURCE_BYTES: usize = 4096;
const MAX_HOST_BYTES: usize = 253;
const MAX_LABEL_BYTES: usize = 63;
const MAX_NAME_BYTES: usize = 255;
const MAX_MCP_PART_BYTES: usize = 128;

/// Unicode format (Cf) characters are invisible and can disguise names (bidi overrides, zero-width).
fn is_format_char(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}' | '\u{8E2}'
        | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}'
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

fn abs_path(s: &str) -> bool {
    match s.strip_prefix('/') {
        Some("") => true,
        Some(rest) => rest
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != ".."),
        None => false,
    }
}

/// Lowercase labels of 1 to 63 bytes: `a-z`, `0-9` and `-`, with no leading or trailing `-`.
fn host(s: &str) -> bool {
    s.split('.').all(|l| {
        (1..=MAX_LABEL_BYTES).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// Splits `host[:port]`. `None` means malformed. Leading zeros in a port are rejected so that
/// equal ports are always equal strings. The host length is checked before any `*.` is removed.
fn host_port(s: &str) -> Option<(&str, Option<u16>)> {
    let (h, port) = match s.split_once(':') {
        Some((h, p)) => {
            let canonical =
                !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && !p.starts_with('0');
            let port = match p.parse::<u16>() {
                Ok(n) if canonical => Some(n),
                _ => None,
            };
            (h, Some(port?))
        }
        None => (s, None),
    };
    (h.len() <= MAX_HOST_BYTES).then_some((h, port))
}

/// Network pattern as `(wildcard, host, port)`. A wildcard needs at least two labels and a last
/// label that is not all digits, so wildcards over IP addresses are rejected.
fn net_pattern(s: &str) -> Option<(bool, &str, Option<u16>)> {
    let (h, port) = host_port(s)?;
    let (wild, h) = match h.strip_prefix("*.") {
        Some(rest) => (true, rest),
        None => (false, h),
    };
    let last_all_digits = h
        .rsplit('.')
        .next()
        .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()));
    let labels_ok = host(h) && (!wild || (h.contains('.') && !last_all_digits));
    labels_ok.then_some((wild, h, port))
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
    valid(kind, s, true)
}

/// Is `s` a well-formed request resource for `kind`?
pub fn valid_resource(kind: ActionKind, s: &str) -> bool {
    valid(kind, s, false)
}

fn valid(kind: ActionKind, s: &str, wildcard: bool) -> bool {
    // Checked for every kind. Control characters include NUL.
    if s.len() > MAX_RESOURCE_BYTES
        || s.chars().any(|c| c.is_control() || is_format_char(c))
        || s.starts_with(char::is_whitespace)
        || s.ends_with(char::is_whitespace)
    {
        return false;
    }
    match kind {
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete => {
            let base = match (wildcard, s.strip_suffix("/**")) {
                // `//**` has an empty segment.
                (true, Some("/")) => return false,
                // `/**` covers the whole tree.
                (true, Some("")) => "/",
                // `/ws/**` covers a directory and its subtree.
                (true, Some(b)) => b,
                // A bare `/` is rejected as a pattern but is valid as a request resource.
                (true, None) if s == "/" => return false,
                // An exact path. A request resource ending in `/**` fails the wildcard check below.
                _ => s,
            };
            abs_path(base) && !base.contains(['*', '?', '[', ']', '{', '}', '\\'])
        }
        ActionKind::NetworkConnect if wildcard => net_pattern(s).is_some(),
        // A request must name a port.
        ActionKind::NetworkConnect => host_port(s).is_some_and(|(h, p)| host(h) && p.is_some()),
        ActionKind::ShellExec => token(s, MAX_NAME_BYTES, b"._+-"),
        ActionKind::McpCall => mcp(s, wildcard),
        ActionKind::SecretAccess => token(s, MAX_NAME_BYTES, b"_.-"),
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
            let (Some((wild, ph, pp)), Some((rh, rp))) =
                (net_pattern(pattern), host_port(resource))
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
