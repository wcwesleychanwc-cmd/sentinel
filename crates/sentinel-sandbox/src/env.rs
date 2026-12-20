//! Environment scrubbing for child processes (SEC-06). An allowlist, not a denylist: a variable
//! that is not named here never reaches the child, so a new secret variable is excluded by default.
//!
//! PATH is kept as is. It can point at agent-writable directories. OS isolation (P4-D1-02) is the
//! real boundary, not this list.
//!
//! shortcut: nothing applies `ScrubbedEnv` to a launched session yet. Upgrade when the session
//! launcher calls `apply`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::process::Command;

const BASE_ALLOWED: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TERM", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR",
    "TZ",
];

/// Substrings that mark a name as a secret. Names are `[A-Z0-9_]+` by the time these are checked.
const SECRET_SUBSTRINGS: &[&str] = &[
    "TOKEN",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "API_KEY",
    "APIKEY",
    "PRIVATE_KEY",
    "CREDENTIAL",
    "AUTH",
    "SESSION",
];

const SECRET_PREFIXES: &[&str] = &[
    "AWS_",
    "GITHUB_",
    "GH_",
    "ANTHROPIC_",
    "OPENAI_",
    "GEMINI_",
    "GOOGLE_",
    "AZURE_",
    "NPM_TOKEN",
    "CARGO_REGISTRY_TOKEN",
];

const NON_UTF8: &str = "<non-utf8>";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvError {
    /// A name is not `[A-Z0-9_]+`.
    InvalidName,
    /// A caller-allowed name looks like a secret. It is refused, not dropped.
    SecretName,
}

impl fmt::Display for EnvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidName => "environment name is not [A-Z0-9_]+",
            Self::SecretName => "environment name looks like a secret",
        })
    }
}

impl std::error::Error for EnvError {}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn looks_secret(name: &str) -> bool {
    SECRET_SUBSTRINGS.iter().any(|s| name.contains(s))
        || SECRET_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// The child environment: only allowed and injected variables, plus the names of what was dropped.
pub struct ScrubbedEnv {
    vars: Vec<(String, String)>,
    removed: Vec<String>,
}

impl ScrubbedEnv {
    /// Clears the child environment, then sets exactly the kept variables.
    pub fn apply(&self, cmd: &mut Command) {
        cmd.env_clear();
        for (name, value) in &self.vars {
            cmd.env(name, value);
        }
    }

    /// Names dropped from the parent environment. Never values.
    pub fn removed_names(&self) -> &[String] {
        &self.removed
    }
}

/// Names only. Values stay out of logs, events and reports (SEC-06).
impl fmt::Debug for ScrubbedEnv {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kept: Vec<&str> = self.vars.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("ScrubbedEnv")
            .field("kept", &kept)
            .field("removed", &self.removed)
            .finish()
    }
}

/// Keeps the base allowlist, `extra_allowed` and `injected` from `parent`, and records every other
/// name as removed. A caller-allowed name that looks like a secret is an error, not a silent drop.
/// Injected names are SENTINEL's own, so they skip the secret-name check.
pub fn scrub_env(
    parent: impl IntoIterator<Item = (OsString, OsString)>,
    extra_allowed: &[&str],
    injected: &[(&str, &str)],
) -> Result<ScrubbedEnv, EnvError> {
    for name in extra_allowed {
        if !valid_name(name) {
            return Err(EnvError::InvalidName);
        }
        if looks_secret(name) {
            return Err(EnvError::SecretName);
        }
    }
    if injected.iter().any(|(name, _)| !valid_name(name)) {
        return Err(EnvError::InvalidName);
    }

    let allowed = |name: &str| BASE_ALLOWED.contains(&name) || extra_allowed.contains(&name);
    let mut vars = BTreeMap::new();
    let mut removed = Vec::new();
    for (name, value) in parent {
        match (name.into_string(), value.into_string()) {
            (Ok(name), Ok(value)) if allowed(&name) => {
                vars.insert(name, value);
            }
            (Ok(name), Ok(_)) => removed.push(name),
            _ => removed.push(NON_UTF8.to_owned()),
        }
    }
    for (name, value) in injected {
        vars.insert((*name).to_owned(), (*value).to_owned());
    }

    Ok(ScrubbedEnv {
        vars: vars.into_iter().collect(),
        removed,
    })
}
