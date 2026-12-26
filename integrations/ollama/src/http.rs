//! Minimal HTTP/1.1 client for a loopback Ollama server: plain TCP, `Connection: close`, no TLS.
//! Responses are read up to the end of the framed message (bounded), then parsed in memory.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

const DEFAULT_PORT: u16 = 11434;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// Largest decoded response body accepted.
pub const MAX_BODY_BYTES: usize = 256 * 1024;
/// Largest raw response read, headers and chunk framing included.
const MAX_RAW_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpError {
    /// Connect failed or timed out, or the socket failed or timed out mid-exchange.
    Unreachable,
    /// Not a 2xx HTTP/1.x response, or framing that cannot be decoded.
    Malformed,
    /// Body or raw response over its cap.
    TooLarge,
}

/// A loopback endpoint. The host is one of three fixed values, so no DNS lookup is needed for IP literals.
#[derive(Debug, PartialEq, Eq)]
pub struct Endpoint {
    host: &'static str,
    port: u16,
}

impl Endpoint {
    /// Accepts `http://` plus `127.0.0.1`, `localhost` or `[::1]`, an optional port and an optional `/`.
    /// Anything else (https, userinfo, other hosts, paths, queries) is rejected.
    pub fn parse(endpoint: &str) -> Option<Self> {
        let rest = endpoint.strip_prefix("http://")?;
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        if !matches!(path, "" | "/") {
            return None;
        }
        for (text, host) in [
            ("127.0.0.1", "127.0.0.1"),
            ("localhost", "localhost"),
            ("[::1]", "::1"),
        ] {
            if authority == text {
                return Some(Self {
                    host,
                    port: DEFAULT_PORT,
                });
            }
            if let Some(port) = authority
                .strip_prefix(text)
                .and_then(|r| r.strip_prefix(':'))
            {
                let port = port.parse().ok().filter(|&p| p != 0)?;
                return Some(Self { host, port });
            }
        }
        None
    }

    fn host_header(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn connect(&self) -> Result<TcpStream, HttpError> {
        let addrs = (self.host, self.port)
            .to_socket_addrs()
            .map_err(|_| HttpError::Unreachable)?;
        // Only loopback addresses are tried, even if `localhost` resolves elsewhere.
        addrs
            .filter(|addr| addr.ip().is_loopback())
            .find_map(|addr| TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok())
            .ok_or(HttpError::Unreachable)
    }
}

/// Sends one request and returns the decoded 2xx body. `timeout` bounds the whole exchange after connect.
pub fn request(
    endpoint: &Endpoint,
    method: &str,
    path: &str,
    body: &[u8],
    timeout: Duration,
) -> Result<Vec<u8>, HttpError> {
    let mut stream = endpoint.connect()?;
    let deadline = Instant::now() + timeout;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|_| HttpError::Unreachable)?;
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        endpoint.host_header(),
        body.len()
    )
    .into_bytes();
    request.extend_from_slice(body);
    stream
        .write_all(&request)
        .map_err(|_| HttpError::Unreachable)?;

    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let left = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or(HttpError::Unreachable)?;
        stream
            .set_read_timeout(Some(left))
            .map_err(|_| HttpError::Unreachable)?;
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len() + n > MAX_RAW_BYTES {
                    return Err(HttpError::TooLarge);
                }
                raw.extend_from_slice(&buf[..n]);
                // A keep-alive server does not close, so stop at the end of the message.
                // `Malformed` here may only mean incomplete, so keep reading.
                match parse_response(&raw, false) {
                    Err(HttpError::Malformed) => {}
                    done => return done,
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return Err(HttpError::Unreachable),
        }
    }
    parse_response(&raw, true)
}

/// `closed` says the server has closed, which is what ends a body with no framing.
fn parse_response(raw: &[u8], closed: bool) -> Result<Vec<u8>, HttpError> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(HttpError::Malformed)?;
    let head = std::str::from_utf8(&raw[..split]).map_err(|_| HttpError::Malformed)?;
    let body = &raw[split + 4..];

    let mut lines = head.split("\r\n");
    let mut status = lines.next().ok_or(HttpError::Malformed)?.split(' ');
    let version = status.next().ok_or(HttpError::Malformed)?;
    let code = status
        .next()
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or(HttpError::Malformed)?;
    if !version.starts_with("HTTP/1.") || !(200..300).contains(&code) {
        return Err(HttpError::Malformed);
    }

    let mut length = None;
    let mut chunked = false;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(HttpError::Malformed)?;
        let (name, value) = (name.trim(), value.trim());
        if name.eq_ignore_ascii_case("content-length") {
            let parsed = value.parse::<usize>().map_err(|_| HttpError::Malformed)?;
            if length.replace(parsed).is_some() {
                return Err(HttpError::Malformed);
            }
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            if !value.eq_ignore_ascii_case("chunked") {
                return Err(HttpError::Malformed);
            }
            chunked = true;
        }
    }

    match (chunked, length) {
        // Both framings at once is ambiguous, so it is refused.
        (true, Some(_)) => Err(HttpError::Malformed),
        (true, None) => decode_chunked(body),
        (false, Some(len)) => {
            if len > MAX_BODY_BYTES {
                return Err(HttpError::TooLarge);
            }
            body.get(..len)
                .map(<[u8]>::to_vec)
                .ok_or(HttpError::Malformed)
        }
        // No length: the body runs until the server closes the connection.
        (false, None) => {
            if body.len() > MAX_BODY_BYTES {
                Err(HttpError::TooLarge)
            } else if !closed {
                Err(HttpError::Malformed)
            } else {
                Ok(body.to_vec())
            }
        }
    }
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>, HttpError> {
    let mut out = Vec::new();
    loop {
        let line_end = data
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or(HttpError::Malformed)?;
        let size = std::str::from_utf8(&data[..line_end])
            .ok()
            .and_then(|line| usize::from_str_radix(line.split(';').next()?.trim(), 16).ok())
            .ok_or(HttpError::Malformed)?;
        data = &data[line_end + 2..];
        // Trailers after the last chunk are not used, so they are ignored.
        if size == 0 {
            return Ok(out);
        }
        if size > MAX_BODY_BYTES - out.len() {
            return Err(HttpError::TooLarge);
        }
        let chunk = data.get(..size).ok_or(HttpError::Malformed)?;
        data = data
            .get(size..)
            .and_then(|rest| rest.strip_prefix(b"\r\n"))
            .ok_or(HttpError::Malformed)?;
        out.extend_from_slice(chunk);
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    fn endpoint_at(port: u16) -> Endpoint {
        Endpoint::parse(&format!("http://127.0.0.1:{port}")).expect("loopback endpoint")
    }

    #[test]
    fn endpoint_accepts_loopback_forms_only() {
        let ok = [
            ("http://127.0.0.1", "127.0.0.1", 11434),
            ("http://127.0.0.1/", "127.0.0.1", 11434),
            ("http://127.0.0.1:9000", "127.0.0.1", 9000),
            ("http://localhost:11434", "localhost", 11434),
            ("http://[::1]", "::1", 11434),
            ("http://[::1]:8080/", "::1", 8080),
        ];
        for (text, host, port) in ok {
            assert_eq!(
                Endpoint::parse(text),
                Some(Endpoint { host, port }),
                "{text}"
            );
        }
        let rejected = [
            "http://10.0.0.1:11434",
            "https://127.0.0.1",
            "http://example.com",
            "http://127.0.0.1.evil.com:11434",
            "http://127.0.0.2:11434",
            "http://user@127.0.0.1",
            "http://127.0.0.1:0",
            "http://127.0.0.1:99999",
            "http://127.0.0.1/api",
            "http://127.0.0.1?x=1",
            "127.0.0.1:11434",
            "",
        ];
        for text in rejected {
            assert_eq!(Endpoint::parse(text), None, "{text}");
        }
    }

    #[test]
    fn chunked_bodies_decode_and_bad_framing_is_malformed() {
        let good = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;ext=1\r\nabc\r\n4\r\ndefg\r\n0\r\n\r\n";
        assert_eq!(parse_response(good, true), Ok(b"abcdefg".to_vec()));

        let no_crlf = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab\r\n";
        assert_eq!(parse_response(no_crlf, true), Err(HttpError::Malformed));

        let bad_size =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nab\r\n0\r\n\r\n";
        assert_eq!(parse_response(bad_size, true), Err(HttpError::Malformed));

        let big = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
            MAX_BODY_BYTES + 1,
            "a".repeat(MAX_BODY_BYTES + 1)
        );
        assert_eq!(
            parse_response(big.as_bytes(), true),
            Err(HttpError::TooLarge)
        );
    }

    #[test]
    fn status_line_and_length_rules() {
        assert_eq!(
            parse_response(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n", true),
            Err(HttpError::Malformed)
        );
        assert_eq!(
            parse_response(b"HTTP/2 200 OK\r\nContent-Length: 2\r\n\r\nhi", true),
            Err(HttpError::Malformed)
        );
        assert_eq!(
            parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhi", true),
            Err(HttpError::Malformed),
            "truncated body"
        );
        assert_eq!(
            parse_response(
                b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\nh",
                true
            ),
            Err(HttpError::Malformed),
            "duplicate length"
        );
        assert_eq!(
            parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n", true),
            Err(HttpError::Malformed),
            "both framings"
        );
        assert_eq!(
            parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi", true),
            Ok(b"hi".to_vec())
        );
    }

    #[test]
    fn silent_server_hits_the_overall_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let endpoint = endpoint_at(listener.local_addr().expect("addr").port());
        let server = thread::spawn(move || {
            let (_stream, _) = listener.accept().expect("accept");
            thread::sleep(Duration::from_secs(2));
        });
        let result = request(
            &endpoint,
            "GET",
            "/api/tags",
            b"",
            Duration::from_millis(200),
        );
        assert_eq!(result, Err(HttpError::Unreachable));
        server.join().expect("server thread");
    }

    #[test]
    fn a_complete_message_does_not_wait_for_the_server_to_close() {
        let send = |response: &'static str, timeout: Duration| {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let endpoint = endpoint_at(listener.local_addr().expect("addr").port());
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().expect("accept");
                stream.write_all(response.as_bytes()).expect("write");
                // Keep-alive: hold the connection until the client drops it.
                let _ = stream.read_to_end(&mut Vec::new());
            });
            let result = request(&endpoint, "GET", "/api/tags", b"", timeout);
            server.join().expect("server thread");
            result
        };
        for complete in [
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n",
        ] {
            let result = send(complete, Duration::from_secs(5));
            assert_eq!(result, Ok(b"hi".to_vec()), "{complete:?}");
        }
        for incomplete in [
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhi",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n",
            "HTTP/1.1 200 OK\r\n\r\nhi",
        ] {
            let result = send(incomplete, Duration::from_millis(200));
            assert_eq!(result, Err(HttpError::Unreachable), "{incomplete:?}");
        }
    }
}
