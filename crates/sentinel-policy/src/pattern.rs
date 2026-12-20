//! Resource syntax and matching: the single grammar, also used by `sentinel-contracts`. Byte-exact and
//! case-sensitive, except `matches_folded`. A pattern or resource that fails `check_pattern` or
//! `check_resource` (or `valid_pattern` or `valid_resource`) is malformed, and the caller must fail closed.

use sentinel_types::{ActionKind, Effect};
use unicode_normalization::UnicodeNormalization;

pub const MAX_RESOURCE_BYTES: usize = 4096;
pub const MAX_HOST_BYTES: usize = 253;
pub const MAX_LABEL_BYTES: usize = 63;
/// Program and secret names.
pub const MAX_NAME_BYTES: usize = 255;
pub const MAX_MCP_PART_BYTES: usize = 128;
/// Glob limits, for deny and require_approval file rules only.
pub const MAX_GLOBSTARS: usize = 4;
pub const MAX_STARS_PER_SEGMENT: usize = 4;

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
    /// A glob rule segment with `? [ ] { }` or `\`.
    GlobChars,
    /// A glob rule segment with more than `MAX_STARS_PER_SEGMENT` `*`.
    TooManyStars,
    /// A glob rule with more than `MAX_GLOBSTARS` `**` segments.
    TooManyGlobstars,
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

/// `check_pattern` for a rule with `effect`. Only deny and require_approval file rules may use the
/// glob forms (`**` segments and `*` inside a segment); allow rules and other kinds are `check_pattern`.
pub fn check_rule_pattern(kind: ActionKind, effect: Effect, s: &str) -> Result<(), PatternError> {
    if effect != Effect::Allow && is_file(kind) {
        common(s)?;
        glob_path(s)
    } else {
        check_pattern(kind, s)
    }
}

/// `check_rule_pattern` as a bool.
pub fn valid_rule_pattern(kind: ActionKind, effect: Effect, s: &str) -> bool {
    check_rule_pattern(kind, effect, s).is_ok()
}

fn is_file(kind: ActionKind) -> bool {
    matches!(
        kind,
        ActionKind::FileRead | ActionKind::FileWrite | ActionKind::FileDelete
    )
}

/// Glob path: absolute, no empty, `.` or `..` segments, at most 4 whole `**` segments, at most 4 `*`
/// per other segment, and none of `? [ ] { } \`.
fn glob_path(s: &str) -> Result<(), PatternError> {
    let rest = s.strip_prefix('/').ok_or(PatternError::NotAbsolute)?;
    if rest.is_empty() {
        return Err(PatternError::PathRoot);
    }
    let mut globstars = 0;
    for seg in rest.split('/') {
        if seg.is_empty() {
            return Err(PatternError::EmptySegment);
        }
        if seg == "." || seg == ".." {
            return Err(PatternError::DotSegment);
        }
        if seg == "**" {
            globstars += 1;
        } else if seg.contains(['?', '[', ']', '{', '}', '\\']) {
            return Err(PatternError::GlobChars);
        } else if seg.matches('*').count() > MAX_STARS_PER_SEGMENT {
            return Err(PatternError::TooManyStars);
        }
    }
    if globstars > MAX_GLOBSTARS {
        return Err(PatternError::TooManyGlobstars);
    }
    Ok(())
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

/// Checked for every kind. Control characters include NUL.
fn common(s: &str) -> Result<(), PatternError> {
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
    Ok(())
}

fn check(kind: ActionKind, s: &str, wildcard: bool) -> Result<(), PatternError> {
    common(s)?;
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

/// Deny and approval matching: the glob forms are allowed, and for files a match also counts after
/// NFC and lowercase folding of both sides (case-insensitive filesystems). Never narrower than `matches`.
pub fn matches_folded(kind: ActionKind, pattern: &str, resource: &str) -> bool {
    matches_with(kind, pattern, resource, true)
        || (is_file(kind) && matches_with(kind, &fold(pattern), &fold(resource), true))
}

/// Does the literal prefix of a deny or approval file `pattern` (its segments before the first one
/// containing `*`) lie at or under `resource`, compared folded like deny rules? For Glob/Grep, whose
/// resource is a search root: a rule below the root must hit, so `/ws/**/.env` and `/ws/a*/x` hit root
/// `/ws` (prefix `/ws`) but not `/other`.
// The evaluator is tool-agnostic, so a root strictly under the prefix (Grep `/ws/src` vs
// `/ws/**/.env`) is caught by the authorizer through `could_match_under`.
pub fn covers_descendant(pattern: &str, resource: &str) -> bool {
    if check_rule_pattern(ActionKind::FileRead, Effect::Deny, pattern).is_err()
        || !valid_resource(ActionKind::FileRead, resource)
    {
        return false;
    }
    let (pattern, root) = (fold(pattern), fold(resource));
    let literal = pattern
        .split('/')
        .take_while(|seg| !seg.contains('*'))
        .collect::<Vec<_>>()
        .join("/");
    root == "/" || literal == root || literal.starts_with(&format!("{root}/"))
}

/// Matches a valid `pattern` (deny grammar) `root`'s subtree: could it match `root` itself or any path
/// below it, compared folded? For a Grep/Glob search root. Malformed input returns true (fail closed).
pub fn could_match_under(pattern: &str, root: &str) -> bool {
    if check_rule_pattern(ActionKind::FileRead, Effect::Deny, pattern).is_err()
        || !valid_resource(ActionKind::FileRead, root)
    {
        return true;
    }
    let (pattern, root) = (fold(pattern), fold(root));
    if root == "/" {
        return true;
    }
    // Some leading run of pattern segments must match the whole root; the rest matches below it.
    let ps: Vec<&str> = pattern[1..].split('/').collect();
    (1..=ps.len()).any(|i| glob_match(&ps[..i].join("/"), &root[1..]))
}

/// Does a valid `pattern` match a valid `resource`? Malformed input never matches.
pub fn matches(kind: ActionKind, pattern: &str, resource: &str) -> bool {
    matches_with(kind, pattern, resource, false)
}

fn matches_with(kind: ActionKind, pattern: &str, resource: &str, glob: bool) -> bool {
    let effect = if glob { Effect::Deny } else { Effect::Allow };
    if !valid_rule_pattern(kind, effect, pattern) || !valid_resource(kind, resource) {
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

    #[test]
    fn could_match_under_cases() {
        for (p, r, want) in [
            ("/ws/**/.env", "/ws/src", true),
            ("/ws/**/.env", "/ws", true),
            ("/ws/**/.env", "/other", false),
            ("/ws/**/.env", "/ws2", false),
            ("/ws/a*/x", "/ws/abc", true),
            ("/ws/a*/x", "/ws/b", false),
            ("/ws/secret/**", "/ws/secret/deep", true),
            ("/ws/x/.env", "/ws", true),
            ("/ws/x/.env", "/ws/y", false),
            ("/**/id_rsa*", "/any/where", true),
            ("/ws/x/.env", "/", true),
            ("/WS/**/.ENV", "/ws/src", true),
            ("/ws/*", "/ws/a/b", false),
            ("/ws/x/.env", "/ws/x/.env/deeper", false),
            ("bad", "/ws", true),
            ("/ws/**/.env", "bad", true),
        ] {
            assert_eq!(could_match_under(p, r), want, "{p} vs {r}");
        }
    }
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
