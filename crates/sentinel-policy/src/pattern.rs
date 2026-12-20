//! Resource syntax and matching. Byte-exact and case-sensitive, except `matches_folded`. A pattern or resource that fails
//! `valid_pattern` or `valid_resource` is malformed, and the caller must fail closed. The limits
//! mirror the contracts validator (`sentinel-contracts`), which this crate does not depend on.

use sentinel_types::{ActionKind, Effect};
use unicode_normalization::UnicodeNormalization;

const MAX_RESOURCE_BYTES: usize = 4096;
const MAX_HOST_BYTES: usize = 253;
const MAX_LABEL_BYTES: usize = 63;
const MAX_NAME_BYTES: usize = 255;
const MAX_MCP_PART_BYTES: usize = 128;
const MAX_GLOBSTARS: usize = 4;
const MAX_STARS_PER_SEGMENT: usize = 4;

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

/// Is `s` a well-formed rule pattern for a rule with `effect`? Only deny and require_approval file
/// rules may use the glob forms (`**` segments and `*` inside a segment); everything else is `valid_pattern`.
pub fn valid_rule_pattern(kind: ActionKind, effect: Effect, s: &str) -> bool {
    if effect != Effect::Allow && is_file(kind) {
        common_ok(s) && glob_path(s)
    } else {
        valid_pattern(kind, s)
    }
}

fn is_file(kind: ActionKind) -> bool {
    matches!(
        kind,
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
    )
}

/// Checked for every kind. Control characters include NUL.
fn common_ok(s: &str) -> bool {
    s.len() <= MAX_RESOURCE_BYTES
        && !s.chars().any(|c| c.is_control() || is_format_char(c))
        && !s.starts_with(char::is_whitespace)
        && !s.ends_with(char::is_whitespace)
}

/// Glob path: absolute, no empty, `.` or `..` segments, at most 4 whole `**` segments, at most 4 `*`
/// per other segment, and none of `? [ ] { } \`.
fn glob_path(s: &str) -> bool {
    let Some(rest) = s.strip_prefix('/') else {
        return false;
    };
    let segs: Vec<&str> = rest.split('/').collect();
    segs.iter().filter(|g| **g == "**").count() <= MAX_GLOBSTARS
        && segs.iter().all(|g| {
            !g.is_empty()
                && *g != "."
                && *g != ".."
                && (*g == "**"
                    || (g.matches('*').count() <= MAX_STARS_PER_SEGMENT
                        && !g.contains(['?', '[', ']', '{', '}', '\\'])))
        })
}

fn valid(kind: ActionKind, s: &str, wildcard: bool) -> bool {
    if !common_ok(s) {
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

/// Deny and approval matching: the glob forms are allowed, and for files a match also counts after
/// NFC and lowercase folding of both sides (case-insensitive filesystems). Never narrower than `matches`.
pub fn matches_folded(kind: ActionKind, pattern: &str, resource: &str) -> bool {
    matches_with(kind, pattern, resource, true)
        || (is_file(kind) && matches_with(kind, &fold(pattern), &fold(resource), true))
}

/// Allow matching: no glob forms. A valid `pattern` against a valid `resource`. Malformed input never matches.
pub fn matches(kind: ActionKind, pattern: &str, resource: &str) -> bool {
    matches_with(kind, pattern, resource, false)
}

fn matches_with(kind: ActionKind, pattern: &str, resource: &str, glob: bool) -> bool {
    let pattern_ok = if glob && is_file(kind) {
        common_ok(pattern) && glob_path(pattern)
    } else {
        valid_pattern(kind, pattern)
    };
    if !pattern_ok || !valid_resource(kind, resource) {
        return false;
    }
    match kind {
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete if glob => {
            glob_match(&pattern[1..], &resource[1..])
        }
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

/// Segment glob over `/`-separated segments (leading `/` already removed). `**` matches zero or more
/// whole segments. Rolling-row DP, so no backtracking blowup. The resource `/` has the one segment "".
fn glob_match(pattern: &str, resource: &str) -> bool {
    let ps: Vec<&str> = pattern.split('/').collect();
    let rs: Vec<&str> = if resource.is_empty() {
        Vec::new()
    } else {
        resource.split('/').collect()
    };
    // next[j]: ps[i + 1..] matches rs[j..].
    let mut next = vec![false; rs.len() + 1];
    next[rs.len()] = true;
    for p in ps.iter().rev() {
        let mut cur = vec![false; rs.len() + 1];
        for j in (0..=rs.len()).rev() {
            cur[j] = if *p == "**" {
                next[j] || (j < rs.len() && cur[j + 1])
            } else {
                j < rs.len() && next[j + 1] && segment_match(p.as_bytes(), rs[j].as_bytes())
            };
        }
        next = cur;
    }
    next[0]
}

/// `*` matches any run of bytes (also empty). Greedy two-pointer, O(pattern x text) worst case. Byte
/// comparison is exact for UTF-8 because a literal run always starts on a character boundary.
fn segment_match(p: &[u8], t: &[u8]) -> bool {
    let (mut i, mut j) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while j < t.len() {
        if i < p.len() && p[i] == b'*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if i < p.len() && p[i] == t[j] {
            i += 1;
            j += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&b| b == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const FR: ActionKind = ActionKind::FileRead;

    /// Shared with `sentinel-contracts` (tests/validation.rs). Both tables must stay identical.
    /// (pattern, valid for deny and require_approval, valid for allow)
    const FILE_PATTERN_TABLE: &[(&str, bool, bool)] = &[
        ("/ws/a/b", true, true),
        ("/ws/**", true, true),
        ("/**", true, true),
        ("/ws/**/.env", true, false),
        ("/ws/**/*.pem", true, false),
        ("/ws/**/**/x", true, false),
        ("/**/a/**/b/**/c/**", true, false),
        ("/ws/*", true, false),
        ("/ws/a*b*c", true, false),
        ("/ws/.*", true, false),
        ("/ws/**x/*", true, false),
        ("/ws/****", true, false),
        ("/ws/a*b*c*d*e", true, false),
        ("/**/**/**/**/**", false, false),
        ("/ws/a*b*c*d*e*f", false, false),
        ("/ws/?", false, false),
        ("/ws/[a]", false, false),
        ("/ws/{a,b}", false, false),
        ("/ws/a\\b", false, false),
        ("ws/**", false, false),
        ("/ws/../**", false, false),
        ("/ws/./**", false, false),
        ("/ws//a", false, false),
        ("/ws/", false, false),
        ("//**", false, false),
        ("/", false, false),
        ("", false, false),
        (" /ws/**", false, false),
        ("/ws/**/a\u{200b}", false, false),
        ("/ws/**/a\u{0}", false, false),
    ];

    #[test]
    fn pattern_table_by_effect() {
        for (p, deny_ok, allow_ok) in FILE_PATTERN_TABLE {
            for effect in [Effect::Deny, Effect::RequireApproval] {
                assert_eq!(
                    valid_rule_pattern(FR, effect, p),
                    *deny_ok,
                    "{effect:?} {p:?}"
                );
            }
            assert_eq!(
                valid_rule_pattern(FR, Effect::Allow, p),
                *allow_ok,
                "allow {p:?}"
            );
            assert_eq!(valid_pattern(FR, p), *allow_ok, "valid_pattern {p:?}");
        }
    }

    #[test]
    fn globs_are_only_for_file_kinds() {
        assert!(!valid_rule_pattern(
            ActionKind::SecretAccess,
            Effect::Deny,
            "A*"
        ));
        assert!(!valid_rule_pattern(
            ActionKind::ShellExec,
            Effect::Deny,
            "c*"
        ));
        assert!(!valid_rule_pattern(
            ActionKind::McpCall,
            Effect::Deny,
            "s/t*"
        ));
    }

    fn glob(p: &str, r: &str) -> bool {
        matches_with(FR, p, r, true)
    }

    #[test]
    fn globstar_matches_zero_or_more_segments() {
        assert!(glob("/ws/**/.env", "/ws/.env"));
        assert!(glob("/ws/**/.env", "/ws/a/b/.env"));
        assert!(!glob("/ws/**/.env", "/ws/.envx"));
        assert!(!glob("/ws/**/.env", "/ws/a/.env/b"));
        assert!(!glob("/ws/**/.env", "/other/.env"));
        assert!(glob("/ws/**", "/ws"));
        assert!(glob("/ws/**", "/ws/a/b"));
        assert!(!glob("/ws/**", "/wsx/a"));
        assert!(glob("/**", "/"));
        assert!(glob("/**", "/a/b"));
        assert!(glob("/**/a/**/b/**", "/a/b"));
        assert!(glob("/**/a/**/b/**", "/x/a/y/z/b/w"));
        assert!(!glob("/**/a/**/b/**", "/b/a"));
    }

    #[test]
    fn star_stays_inside_one_segment() {
        assert!(glob("/ws/**/*.pem", "/ws/k.pem"));
        assert!(glob("/ws/**/*.pem", "/ws/a/.pem"));
        assert!(glob("/ws/**/*.pem", "/ws/a/b/k.pem"));
        assert!(!glob("/ws/**/*.pem", "/ws/k.pemx"));
        assert!(!glob("/ws/*.pem", "/ws/a/k.pem"));
        assert!(!glob("/ws/*", "/ws/a/b"));
        assert!(!glob("/ws/a*b", "/ws/a/b"));
        assert!(glob("/ws/*", "/ws/a"));
        assert!(glob("/ws/*", "/ws/.hidden"));
        assert!(glob("/ws/a*b*c", "/ws/abc"));
        assert!(glob("/ws/a*b*c", "/ws/aXXbYYc"));
        assert!(!glob("/ws/a*b*c", "/ws/aXXcYYb"));
        assert!(glob("/ws/*é*", "/ws/caféx"));
    }

    #[test]
    fn deny_matching_is_folded() {
        assert!(matches_folded(FR, "/ws/**/.ENV", "/ws/a/.env"));
        assert!(matches_folded(FR, "/ws/**/*.pem", "/WS/A/K.PEM"));
        assert!(matches_folded(FR, "/ws/**/.env", "/ws/a/.env"));
        assert!(matches_folded(FR, "/ws/**/café", "/ws/CAFE\u{301}"));
        assert!(!matches_folded(FR, "/ws/*", "/ws/a/b"));
        // Allow matching has no glob forms.
        assert!(!matches(FR, "/ws/**/.env", "/ws/.env"));
    }

    #[test]
    fn pathological_glob_terminates() {
        let path = format!("/a{}", "/x".repeat(200));
        let t = Instant::now();
        assert!(!glob("/a/**/**/**/**/x*x*x*x*y", &path));
        let deep = format!("/a{}/xxxxxxxxxxxxxxxxxxxx", "/x".repeat(198));
        assert!(!glob("/**/x*x*x*x*y/**/**/**", &deep));
        assert!(t.elapsed().as_secs() < 1, "{:?}", t.elapsed());
        let long = format!("/a/{}", "x".repeat(4000));
        assert!(!glob("/a/*x*x*x*y", &long));
        assert!(t.elapsed().as_secs() < 1, "{:?}", t.elapsed());
    }
}
