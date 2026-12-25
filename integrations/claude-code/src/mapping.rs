//! Maps a Claude Code tool call to an ActionKind and a raw resource. Pure and unit-tested.

use sentinel_types::ActionKind;
use serde_json::Value;

#[derive(Debug, PartialEq, Eq)]
pub enum Mapped {
    /// Ask the backend.
    Action(ActionKind, String),
    /// Tool with no side effect of its own: no backend call.
    Passthrough,
    /// Deny, with a fixed reason (never includes input content).
    Deny(&'static str),
}

/// Tools that perform no side effects by themselves. Subagents (Agent/Task) run their own tool
/// calls, and those pass through this hook too, unless the agent runs remotely (denied below).
/// ToolSearch only loads tool definitions; a loaded tool is still checked when it is called.
/// Everything not mapped and not listed is denied.
const NO_SIDE_EFFECT_TOOLS: &[&str] = &["TodoWrite", "ToolSearch", "Agent", "Task"];

fn str_field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key)?.as_str().filter(|s| !s.is_empty())
}

/// `https://host[:port]/...` to `host:port` (lowercase). Userinfo, IPv6 and other schemes deny.
pub fn url_host_port(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    // WebFetch upgrades http to https, so both default to 443. An explicit port is kept as written.
    let http = scheme.eq_ignore_ascii_case("http");
    if !http && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains(['@', '[', ']', '\\']) {
        return None;
    }
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .ok()
                .filter(|_| p.bytes().all(|b| b.is_ascii_digit()))?,
        ),
        None => (authority, 443),
    };
    // URL parsers drop `:80` from http, so the upgrade could go to 443 instead. Deny rather than guess.
    if http && port == 80 {
        return None;
    }
    (!host.is_empty()).then(|| format!("{}:{port}", host.to_ascii_lowercase()))
}

/// `mcp__<server>__<tool>`: split at the first `__` after the prefix; names where that split is ambiguous deny.
pub fn mcp_resource(tool_name: &str) -> Option<String> {
    let (server, tool) = tool_name.strip_prefix("mcp__")?.split_once("__")?;
    // `files___x` and `files__evil__x` are ambiguous: server `files_` or `files`. Deny both.
    let ambiguous = server.ends_with('_') || tool.starts_with('_') || tool.contains("__");
    (!server.is_empty() && !tool.is_empty() && !ambiguous).then(|| format!("{server}/{tool}"))
}

pub fn map_tool(tool_name: &str, input: &Value, cwd: &str) -> Mapped {
    let action = |k, r: Option<&str>| match r {
        Some(r) => Mapped::Action(k, r.to_owned()),
        None => Mapped::Deny("tool input missing a required field"),
    };
    match tool_name {
        "Read" => action(ActionKind::FileRead, str_field(input, "file_path")),
        "Write" | "Edit" => action(ActionKind::FileWrite, str_field(input, "file_path")),
        "NotebookEdit" => action(ActionKind::FileWrite, str_field(input, "notebook_path")),
        // An absolute or `..` glob pattern escapes the search root, which is all that is checked.
        "Glob"
            if str_field(input, "pattern")
                .is_some_and(|p| p.starts_with('/') || p.split('/').any(|s| s == "..")) =>
        {
            Mapped::Deny("glob pattern escapes the search root")
        }
        "Glob" | "Grep" => match input.get("path") {
            None | Some(Value::Null) => action(ActionKind::FileRead, Some(cwd)),
            Some(Value::String(p)) if !p.is_empty() => action(ActionKind::FileRead, Some(p)),
            _ => Mapped::Deny("tool input has an invalid path"),
        },
        "Bash" => action(ActionKind::ShellExec, str_field(input, "command")),
        "WebFetch" => match str_field(input, "url").and_then(url_host_port) {
            Some(hp) => Mapped::Action(ActionKind::NetworkConnect, hp),
            None => Mapped::Deny("url could not be parsed"),
        },
        t if t.starts_with("mcp__") => match mcp_resource(t) {
            Some(r) => Mapped::Action(ActionKind::McpCall, r),
            None => Mapped::Deny("malformed MCP tool name"),
        },
        // A remote agent runs where this local hook does not apply.
        "Agent" | "Task"
            if !matches!(input.get("isolation"), None | Some(Value::Null))
                && str_field(input, "isolation") != Some("worktree") =>
        {
            Mapped::Deny(
                "remote or unknown agent isolation is not covered by SENTINEL, retrying won't help",
            )
        }
        t if NO_SIDE_EFFECT_TOOLS.contains(&t) => Mapped::Passthrough,
        _ => Mapped::Deny("tool is not covered by SENTINEL, retrying won't help"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn m(tool: &str, input: Value) -> Mapped {
        map_tool(tool, &input, "/cwd")
    }
    fn act(k: ActionKind, r: &str) -> Mapped {
        Mapped::Action(k, r.into())
    }

    #[test]
    fn file_tools() {
        assert_eq!(
            m("Read", json!({"file_path":"/a/b"})),
            act(ActionKind::FileRead, "/a/b")
        );
        assert_eq!(
            m("Write", json!({"file_path":"/a/b","content":"x"})),
            act(ActionKind::FileWrite, "/a/b")
        );
        assert_eq!(
            m("Edit", json!({"file_path":"/a/b"})),
            act(ActionKind::FileWrite, "/a/b")
        );
        assert_eq!(
            m("NotebookEdit", json!({"notebook_path":"/a/n.ipynb"})),
            act(ActionKind::FileWrite, "/a/n.ipynb")
        );
        assert!(matches!(m("Read", json!({})), Mapped::Deny(_)));
        assert!(matches!(m("Read", json!({"file_path":5})), Mapped::Deny(_)));
    }

    #[test]
    fn glob_grep_default_to_cwd() {
        assert_eq!(
            m("Glob", json!({"pattern":"*"})),
            act(ActionKind::FileRead, "/cwd")
        );
        assert_eq!(
            m("Grep", json!({"path":"/x"})),
            act(ActionKind::FileRead, "/x")
        );
        assert!(matches!(m("Grep", json!({"path":7})), Mapped::Deny(_)));
    }

    #[test]
    fn bash_and_web() {
        assert_eq!(
            m("Bash", json!({"command":"ls -la"})),
            act(ActionKind::ShellExec, "ls -la")
        );
        assert!(matches!(m("Bash", json!({})), Mapped::Deny(_)));
        assert_eq!(
            m("WebFetch", json!({"url":"https://Example.com/x"})),
            act(ActionKind::NetworkConnect, "example.com:443")
        );
        assert_eq!(
            m("WebFetch", json!({"url":"http://a.b:8080?q"})),
            act(ActionKind::NetworkConnect, "a.b:8080")
        );
        assert_eq!(
            m("WebFetch", json!({"url":"HTTP://a.b/x"})),
            act(ActionKind::NetworkConnect, "a.b:443")
        );
        assert_eq!(
            m("WebFetch", json!({"url":"http://a.b:8080"})),
            act(ActionKind::NetworkConnect, "a.b:8080")
        );
        for ambiguous in ["http://a.b:80", "http://a.b:080/x"] {
            let v = m("WebFetch", json!({"url": ambiguous}));
            assert!(matches!(v, Mapped::Deny(_)), "{ambiguous}");
        }
    }

    #[test]
    fn malformed_urls_deny() {
        for u in [
            "",
            "example.com",
            "ftp://a.b/",
            "https://",
            "https://u@a.b/",
            "https://[::1]/",
            "https://a.b:x/",
            "https://a.b:/",
            "https://a.b:99999/",
            "https://a.b:+80/",
        ] {
            assert!(
                matches!(m("WebFetch", json!({"url":u})), Mapped::Deny(_)),
                "{u}"
            );
        }
    }

    #[test]
    fn glob_pattern_cannot_escape_root() {
        for p in ["../../etc/*", "/etc/*", "a/../b", ".."] {
            let v = m("Glob", json!({"pattern":p,"path":"/ws"}));
            assert!(matches!(v, Mapped::Deny(_)), "{p}");
        }
        assert_eq!(
            m("Glob", json!({"pattern":"src/**/*.rs","path":"/ws"})),
            act(ActionKind::FileRead, "/ws")
        );
        assert_eq!(
            m("Grep", json!({"pattern":"/etc/x","path":"/ws"})),
            act(ActionKind::FileRead, "/ws")
        );
    }

    #[test]
    fn mcp_names() {
        assert_eq!(
            m("mcp__files__read_file", json!({})),
            act(ActionKind::McpCall, "files/read_file")
        );
        assert_eq!(
            m("mcp__files__read", json!({})),
            act(ActionKind::McpCall, "files/read")
        );
        for t in [
            "mcp__",
            "mcp__files",
            "mcp____x",
            "mcp__files__",
            "mcp__files___x",
            "mcp__files__evil__x",
            "mcp__files__a__b",
        ] {
            assert!(matches!(m(t, json!({})), Mapped::Deny(_)), "{t}");
        }
    }

    #[test]
    fn agents_pass_only_when_they_run_locally() {
        for t in ["Agent", "Task"] {
            for local in [json!({"isolation":null}), json!({"isolation":"worktree"})] {
                assert_eq!(m(t, local), Mapped::Passthrough);
            }
            for other in [
                json!("remote"),
                json!(""),
                json!("Worktree"),
                json!(true),
                json!(["worktree"]),
                json!({}),
            ] {
                let v = m(t, json!({"isolation": other}));
                assert!(matches!(v, Mapped::Deny(_)), "{t} {other}");
            }
        }
    }

    #[test]
    fn unmapped_tools() {
        for t in ["TodoWrite", "ToolSearch", "Agent", "Task"] {
            assert_eq!(m(t, json!({})), Mapped::Passthrough);
        }
        for t in [
            "WebSearch",
            "Skill",
            "NotebookRead",
            "Monitor",
            "Unknown",
            "",
            "read",
        ] {
            assert!(matches!(m(t, json!({})), Mapped::Deny(_)), "{t}");
        }
    }
}
