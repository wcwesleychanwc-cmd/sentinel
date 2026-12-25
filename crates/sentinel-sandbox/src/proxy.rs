//! The only way out of an isolated session: a loopback HTTP proxy that asks before every connection.

use std::io;

/// Runs until dropped.
pub struct EgressProxy {
    port: u16,
}

impl EgressProxy {
    /// Listens on `127.0.0.1` on a free port. `allowed(host, port)` is asked for every connection, with the
    /// host in lowercase.
    pub fn start(_allowed: impl Fn(&str, u16) -> bool + Send + Sync + 'static) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}
