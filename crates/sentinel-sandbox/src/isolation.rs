//! Operating system limits for the agent process, built from the contract.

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
pub fn isolated_argv(
    _limits: &Isolation,
    _program: &Path,
    _args: &[OsString],
) -> Result<Vec<OsString>, IsolationError> {
    Err(IsolationError::UnsupportedPlatform)
}
