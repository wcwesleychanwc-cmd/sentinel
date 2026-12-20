//! Resource syntax and matching. Byte-exact and case-sensitive. A pattern or resource that fails
//! `valid` is malformed, and the caller must fail closed.

use sentinel_types::ActionKind;

fn plain(s: &str) -> bool {
    !s.is_empty() && !s.contains('*') && !s.contains(char::is_whitespace)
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

fn host(s: &str) -> bool {
    s.split('.').all(|l| {
        !l.is_empty()
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// Splits `host[:port]`. `None` means malformed. Leading zeros in a port are rejected so that
/// equal ports are always equal strings.
fn host_port(s: &str) -> Option<(&str, Option<u16>)> {
    let (h, port) = match s.split_once(':') {
        Some((h, p)) => {
            let ok = !p.starts_with('0') && p.bytes().all(|b| b.is_ascii_digit());
            (h, Some(p.parse::<u16>().ok().filter(|_| ok)?))
        }
        None => (s, None),
    };
    Some((h, port))
}

/// Network host part of a pattern: `Some((wildcard, host))`.
fn net_pattern(s: &str) -> Option<(bool, &str, Option<u16>)> {
    let (h, port) = host_port(s)?;
    let (wild, h) = match h.strip_prefix("*.") {
        Some(rest) => (true, rest),
        None => (false, h),
    };
    let labels_ok = host(h) && (!wild || h.contains('.'));
    labels_ok.then_some((wild, h, port))
}

/// `server/tool`, or `server/*` when `wild` is allowed.
fn mcp(s: &str, wild: bool) -> bool {
    match s.split_once('/') {
        Some((server, tool)) => {
            plain(server)
                && !server.contains('/')
                && !tool.contains('/')
                && (plain(tool) || (wild && tool == "*"))
        }
        None => false,
    }
}

/// Is `s` well formed as a request resource (`wildcard == false`) or as a rule pattern?
pub fn valid(kind: ActionKind, s: &str, wildcard: bool) -> bool {
    // NUL and other control characters are never legitimate here; reject before matching.
    if s.chars().any(char::is_control) {
        return false;
    }
    match kind {
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete => {
            // A trailing `/**` is only valid on a rule pattern, and never as `//**`.
            let base = match (wildcard, s.strip_suffix("/**")) {
                (true, Some("/")) => return false,
                (true, Some("")) => "/",
                (true, Some(b)) => b,
                _ => s,
            };
            abs_path(base) && !base.contains('*')
        }
        ActionKind::NetworkConnect if wildcard => net_pattern(s).is_some(),
        ActionKind::NetworkConnect => host_port(s).is_some_and(|(h, _)| host(h)),
        ActionKind::ShellExec => plain(s) && !s.contains('/'),
        ActionKind::McpCall => mcp(s, wildcard),
        ActionKind::SecretAccess => plain(s),
    }
}

/// Does a valid `pattern` match a valid `resource`? Malformed input never matches.
pub fn matches(kind: ActionKind, pattern: &str, resource: &str) -> bool {
    if !valid(kind, pattern, true) || !valid(kind, resource, false) {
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
