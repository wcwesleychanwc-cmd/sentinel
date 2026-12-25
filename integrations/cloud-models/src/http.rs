//! One HTTPS request to a fixed provider host. No redirects, a total time limit and an answer size
//! limit. Errors carry nothing from the request or the answer.

use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

use sentinel_types::CloudProvider;
use serde_json::Value;
use ureq::Agent;
use ureq::http::HeaderValue;
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use zeroize::Zeroizing;

use crate::ApiKey;

pub(crate) const MAX_ANSWER: usize = 256 * 1024;

#[derive(Debug)]
pub(crate) enum SendError {
    /// Not reached, timed out, or the answer stopped part way.
    Unreachable,
    TooLarge,
}

/// The system's trusted roots, read once. With none, every request fails.
fn roots() -> &'static [Certificate<'static>] {
    static ROOTS: LazyLock<Vec<Certificate<'static>>> = LazyLock::new(|| {
        // Only fails when a provider is already installed, which serves as well.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        rustls_native_certs::load_native_certs()
            .certs
            .iter()
            .map(|cert| Certificate::from_der(cert).to_owned())
            .collect()
    });
    &ROOTS
}

/// `GET` without a body, `POST` with one. Returns the status and the body of the answer.
pub(crate) fn send(
    provider: CloudProvider,
    url: &str,
    key: &ApiKey,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<(u16, Vec<u8>), SendError> {
    let mut config = Agent::config_builder()
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        // For the whole exchange, so a slow trickle cannot outlast it.
        .timeout_global(Some(timeout))
        // Tests talk plain HTTP to a local stub, and never through the machine's proxy.
        .https_only(!cfg!(test))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::new_with_certs(roots()))
                .build(),
        );
    if cfg!(test) {
        config = config.proxy(None);
    }
    let agent = Agent::new_with_config(config.build());
    let (name, value) = match provider {
        CloudProvider::Anthropic => ("x-api-key", Zeroizing::new(key.expose().to_owned())),
        CloudProvider::Openai => (
            "authorization",
            Zeroizing::new(format!("Bearer {}", key.expose())),
        ),
        CloudProvider::Gemini => ("x-goog-api-key", Zeroizing::new(key.expose().to_owned())),
    };
    let mut value = HeaderValue::from_str(&value).map_err(|_| SendError::Unreachable)?;
    value.set_sensitive(true);
    let version = (provider == CloudProvider::Anthropic).then_some("2023-06-01");
    let response = match body {
        Some(body) => {
            let mut request = agent
                .post(url)
                .header(name, value)
                .header("content-type", "application/json");
            if let Some(version) = version {
                request = request.header("anthropic-version", version);
            }
            request.send(body.to_string())
        }
        None => {
            let mut request = agent.get(url).header(name, value);
            if let Some(version) = version {
                request = request.header("anthropic-version", version);
            }
            request.call()
        }
    };
    let mut response = response.map_err(|_| SendError::Unreachable)?;
    let status = response.status().as_u16();
    let mut answer = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_ANSWER as u64 + 1)
        .read_to_end(&mut answer)
        .map_err(|_| SendError::Unreachable)?;
    if answer.len() > MAX_ANSWER {
        return Err(SendError::TooLarge);
    }
    Ok((status, answer))
}
