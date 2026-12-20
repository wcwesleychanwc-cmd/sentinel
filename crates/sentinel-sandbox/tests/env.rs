//! Environment scrubbing tests (SEC-06). Synthetic dummy values only. Each value is a marker string,
//! so a leak shows up in an assertion.

use sentinel_sandbox::{EnvError, ScrubbedEnv, scrub_env};
use std::ffi::OsString;
use std::process::Command;

const DROPPED_VALUES: [&str; 4] = [
    "MARKER-ANTHROPIC-DUMMY",
    "MARKER-AWS-DUMMY",
    "MARKER-GITHUB-DUMMY",
    "MARKER-RANDOM-DUMMY",
];
const SESSION_VALUE: &str = "MARKER-SESSION-DUMMY";

fn pairs(items: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    items
        .iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)))
        .collect()
}

fn parent() -> Vec<(OsString, OsString)> {
    pairs(&[
        ("ANTHROPIC_API_KEY", DROPPED_VALUES[0]),
        ("AWS_SECRET_ACCESS_KEY", DROPPED_VALUES[1]),
        ("GITHUB_TOKEN", DROPPED_VALUES[2]),
        ("RANDOM_VAR", DROPPED_VALUES[3]),
        ("HOME", "MARKER-HOME-DUMMY"),
        ("PATH", "MARKER-PATH-DUMMY"),
    ])
}

/// What `apply` would give a child, read back through `Command::get_envs`. Sorted.
fn child_pairs(env: &ScrubbedEnv) -> Vec<(String, String)> {
    let mut cmd = Command::new("true");
    env.apply(&mut cmd);
    let mut out: Vec<(String, String)> = cmd
        .get_envs()
        .filter_map(|(k, v)| Some((k.to_str()?.to_owned(), v?.to_str()?.to_owned())))
        .collect();
    out.sort();
    out
}

fn child_names(env: &ScrubbedEnv) -> Vec<String> {
    child_pairs(env).into_iter().map(|(k, _)| k).collect()
}

#[test]
fn keeps_base_and_injected_only() {
    let env = scrub_env(
        parent(),
        &[],
        &[
            ("SENTINEL_SOCKET", "MARKER-SOCKET-DUMMY"),
            ("SENTINEL_SESSION_TOKEN", SESSION_VALUE),
            ("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1"),
        ],
    )
    .unwrap();
    assert_eq!(
        child_names(&env),
        [
            "CLAUDE_CODE_DISABLE_FILE_MENTIONS",
            "HOME",
            "PATH",
            "SENTINEL_SESSION_TOKEN",
            "SENTINEL_SOCKET",
        ]
    );
}

#[test]
fn extra_allowed_name_is_kept() {
    let mut p = parent();
    p.extend(pairs(&[("MY_TOOL_HOME", "MARKER-TOOL-DUMMY")]));
    let env = scrub_env(p, &["MY_TOOL_HOME"], &[]).unwrap();
    assert!(child_names(&env).contains(&"MY_TOOL_HOME".to_owned()));
}

#[test]
fn extra_allowed_secret_like_name_is_error() {
    assert_eq!(
        scrub_env(parent(), &["MY_API_TOKEN"], &[]).unwrap_err(),
        EnvError::SecretName
    );
    for name in ["AWS_REGION", "GH_HOST", "MY_PASSWD", "SESSION_DIR"] {
        assert_eq!(
            scrub_env(parent(), &[name], &[]).unwrap_err(),
            EnvError::SecretName,
            "{name}"
        );
    }
}

#[test]
fn invalid_name_is_error() {
    assert_eq!(
        scrub_env(parent(), &["my_tool"], &[]).unwrap_err(),
        EnvError::InvalidName
    );
    assert_eq!(
        scrub_env(parent(), &[], &[("BAD=NAME", "x")]).unwrap_err(),
        EnvError::InvalidName
    );
}

#[test]
fn injected_session_token_is_kept_with_value() {
    let env = scrub_env(parent(), &[], &[("SENTINEL_SESSION_TOKEN", SESSION_VALUE)]).unwrap();
    assert!(child_pairs(&env).contains(&(
        "SENTINEL_SESSION_TOKEN".to_owned(),
        SESSION_VALUE.to_owned()
    )));
}

#[test]
fn debug_output_has_names_but_no_values() {
    let env = scrub_env(parent(), &[], &[("SENTINEL_SESSION_TOKEN", SESSION_VALUE)]).unwrap();
    let debug = format!("{env:?}");
    assert!(debug.contains("HOME") && debug.contains("ANTHROPIC_API_KEY"));
    for value in DROPPED_VALUES.iter().copied().chain([
        SESSION_VALUE,
        "MARKER-HOME-DUMMY",
        "MARKER-PATH-DUMMY",
    ]) {
        assert!(!debug.contains(value), "Debug leaked a value: {debug}");
    }
}

#[test]
fn removed_names_are_names_only() {
    let env = scrub_env(parent(), &[], &[]).unwrap();
    let mut removed = env.removed_names().to_vec();
    removed.sort();
    assert_eq!(
        removed,
        [
            "ANTHROPIC_API_KEY",
            "AWS_SECRET_ACCESS_KEY",
            "GITHUB_TOKEN",
            "RANDOM_VAR",
        ]
    );
}

#[cfg(unix)]
#[test]
fn non_utf8_name_and_value_are_dropped() {
    use std::os::unix::ffi::OsStringExt;
    let mut p = pairs(&[("PATH", "MARKER-PATH-DUMMY")]);
    p.push((OsString::from_vec(vec![0xff, 0xfe]), OsString::from("x")));
    p.push((OsString::from("HOME"), OsString::from_vec(vec![0xff])));
    let env = scrub_env(p, &[], &[]).unwrap();
    assert_eq!(env.removed_names(), ["<non-utf8>", "<non-utf8>"]);
    assert_eq!(child_names(&env), ["PATH"]);
}

#[cfg(unix)]
#[test]
fn apply_gives_child_only_kept_vars() {
    let bin = std::path::Path::new("/usr/bin/env");
    if !bin.exists() {
        eprintln!("skipped: /usr/bin/env is missing");
        return;
    }
    let env = scrub_env(
        parent(),
        &[],
        &[
            ("SENTINEL_SOCKET", "MARKER-SOCKET-DUMMY"),
            ("SENTINEL_SESSION_TOKEN", SESSION_VALUE),
            ("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1"),
        ],
    )
    .unwrap();
    let mut cmd = Command::new(bin);
    env.apply(&mut cmd);
    let out = cmd.output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    let mut names: Vec<&str> = stdout
        .lines()
        .filter_map(|line| line.split_once('=').map(|(k, _)| k))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "CLAUDE_CODE_DISABLE_FILE_MENTIONS",
            "HOME",
            "PATH",
            "SENTINEL_SESSION_TOKEN",
            "SENTINEL_SOCKET",
        ]
    );
    for value in DROPPED_VALUES {
        assert!(!stdout.contains(value), "child saw a dropped value");
    }
}
