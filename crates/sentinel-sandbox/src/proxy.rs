//! The only way out of an isolated session: a loopback HTTP proxy that asks before every connection.
//!
//! Targets are never logged. shortcut: a tunnel is judged by its CONNECT host, not by the TLS name inside it, so
//! a server shared with an allowed host can be reached through it. Upgrade by reading the ClientHello.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{
    IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs,
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_HEAD: usize = 16 * 1024;
const HEAD_TIME: Duration = Duration::from_secs(10);
const CONNECT_TIME: Duration = Duration::from_secs(10);
const MAX_CONNECTIONS: usize = 128;
/// How often an open connection asks `allowed` again.
const RECHECK: Duration = Duration::from_secs(1);

type Allowed = Box<dyn Fn(&str, u16) -> bool + Send + Sync>;

struct Shared {
    allowed: Allowed,
    stop: AtomicBool,
    active: AtomicUsize,
    /// Every open socket by connection, so dropping the proxy can close them.
    open: Mutex<HashMap<u64, Vec<TcpStream>>>,
}

impl Shared {
    /// False once the proxy is stopping, so nothing is opened after `drop` has closed everything.
    fn track(&self, id: u64, stream: &TcpStream) -> bool {
        let (Ok(mut open), Ok(clone)) = (self.open.lock(), stream.try_clone()) else {
            return false;
        };
        if self.stop.load(Ordering::SeqCst) {
            return false;
        }
        open.entry(id).or_default().push(clone);
        true
    }
}

/// Frees the connection's slot however its thread ends.
struct Slot(Arc<Shared>, u64);

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut open) = self.0.open.lock() {
            open.remove(&self.1);
        }
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Runs until dropped.
pub struct EgressProxy {
    port: u16,
    shared: Arc<Shared>,
    accept: Option<JoinHandle<()>>,
}

impl EgressProxy {
    /// Listens on `127.0.0.1` on a free port. `allowed(host, port)` is asked for every connection, with the
    /// host in lowercase.
    pub fn start(allowed: impl Fn(&str, u16) -> bool + Send + Sync + 'static) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            allowed: Box::new(allowed),
            stop: AtomicBool::new(false),
            active: AtomicUsize::new(0),
            open: Mutex::new(HashMap::new()),
        });
        let state = Arc::clone(&shared);
        let accept = thread::Builder::new().spawn(move || {
            let mut id = 0;
            for stream in listener.incoming() {
                if state.stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else {
                    thread::sleep(Duration::from_millis(50));
                    continue;
                };
                id += 1;
                if state.active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    state.active.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let slot = Slot(Arc::clone(&state), id);
                // If no thread starts, the closure is dropped, which closes the stream and frees the slot.
                let _ = thread::Builder::new().spawn(move || serve(&slot.0, slot.1, stream));
            }
        })?;
        Ok(Self {
            port,
            shared,
            accept: Some(accept),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for EgressProxy {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // Wakes `accept`; the listener closes when its thread returns.
        if TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok()
            && let Some(accept) = self.accept.take()
        {
            let _ = accept.join();
        }
        if let Ok(open) = self.shared.open.lock() {
            for stream in open.values().flatten() {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
    }
}

/// Where a request wants to go, and what to send there first.
struct Request {
    host: String,
    port: u16,
    /// `None` for CONNECT. Otherwise the rewritten head and the length of the body that follows it.
    forward: Option<(Vec<u8>, u64)>,
}

#[derive(Clone, Copy)]
enum Refusal {
    BadRequest,
    Forbidden,
    BadGateway,
}

fn refuse(mut client: TcpStream, why: Refusal) {
    let (status, text) = match why {
        Refusal::BadRequest => ("400 Bad Request", "SENTINEL could not read this request."),
        Refusal::Forbidden => ("403 Forbidden", "SENTINEL blocked this connection."),
        Refusal::BadGateway => ("502 Bad Gateway", "SENTINEL could not reach the server."),
    };
    let _ = write!(
        client,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    finish(&mut client);
}

/// Ends the answer and reads off what the client still sends: closing with unread input resets the connection,
/// which can lose the answer.
fn finish(client: &mut TcpStream) {
    let _ = client.shutdown(Shutdown::Write);
    let _ = client.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = io::copy(&mut client.take(MAX_HEAD as u64), &mut io::sink());
}

/// The head, and whatever the client sent after it.
fn read_head(client: &mut TcpStream) -> Option<(Vec<u8>, Vec<u8>)> {
    let deadline = Instant::now() + HEAD_TIME;
    let mut data = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = data.split_off(end + 4);
            return (data.len() <= MAX_HEAD).then_some((data, rest));
        }
        let left = deadline.checked_duration_since(Instant::now())?;
        if data.len() > MAX_HEAD || left.is_zero() {
            return None;
        }
        client.set_read_timeout(Some(left)).ok()?;
        match client.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => data.extend_from_slice(&chunk[..n]),
        }
    }
}

/// `host[:port]`, host lowercased without a trailing dot. No userinfo, no IPv6 literal.
fn authority(text: &str, default_port: Option<u16>) -> Option<(String, u16)> {
    let (host, port) = match text.split_once(':') {
        Some((host, port)) => {
            if !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (host, port.parse().ok().filter(|p| *p != 0)?)
        }
        None => (text, default_port?),
    };
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    let ok = host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    ok.then(|| (host.to_owned(), port))
}

/// Strict on purpose: anything a server might read differently from this proxy is refused.
fn parse(head: &[u8]) -> Option<Request> {
    let text = std::str::from_utf8(head).ok()?.strip_suffix("\r\n\r\n")?;
    let mut lines = text.split("\r\n");
    let parts: Vec<&str> = lines.next()?.split(' ').collect();
    let [method, target, version] = parts[..] else {
        return None;
    };
    let token = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    };
    if !token(method)
        || !matches!(version, "HTTP/1.1" | "HTTP/1.0")
        || !target.bytes().all(|b| b.is_ascii_graphic())
    {
        return None;
    }
    let mut headers = Vec::new();
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if !token(name) || value.contains(|c: char| c != '\t' && c.is_control()) {
            return None;
        }
        headers.push((name, value.trim_matches([' ', '\t'])));
    }
    if method == "CONNECT" {
        let (host, port) = authority(target, None)?;
        return Some(Request {
            host,
            port,
            forward: None,
        });
    }
    let rest = target
        .get(..7)
        .filter(|s| s.eq_ignore_ascii_case("http://"))
        .and_then(|_| target.get(7..))?;
    let split = rest.find(['/', '?']).unwrap_or(rest.len());
    let (name, path) = rest.split_at(split);
    let (host, port) = authority(name, Some(80))?;
    if path.contains('#') {
        return None;
    }
    let slash = if path.starts_with('/') { "" } else { "/" };
    let port_text = if port == 80 {
        String::new()
    } else {
        format!(":{port}")
    };
    let mut out = format!("{method} {slash}{path} HTTP/1.1\r\nHost: {host}{port_text}\r\n");
    let mut body = None;
    for (name, value) in headers {
        let is = |other: &str| name.eq_ignore_ascii_case(other);
        // A body whose end is not a plain length could carry a second request to a host never asked about.
        if is("transfer-encoding") {
            return None;
        }
        if is("content-length") {
            if body.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            body = Some(value.parse::<u64>().ok()?);
        }
        let dropped = ["host", "connection", "keep-alive", "upgrade", "te"]
            .iter()
            .any(|n| is(n))
            || name.to_ascii_lowercase().starts_with("proxy-");
        if !dropped {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    out.push_str("Connection: close\r\n\r\n");
    Some(Request {
        host,
        port,
        forward: Some((out.into_bytes(), body.unwrap_or(0))),
    })
}

/// Addresses that lead back into this machine or its network.
fn is_local(ip: IpAddr) -> bool {
    fn v4(ip: Ipv4Addr) -> bool {
        let [a, b, ..] = ip.octets();
        ip.is_loopback()
            || ip.is_link_local()
            || ip.is_private()
            || ip.is_multicast()
            || a == 0
            || a >= 240
            // Shared address space (carrier NAT, VPN meshes).
            || (a == 100 && (64..128).contains(&b))
    }
    fn v6(ip: Ipv6Addr) -> bool {
        let s = ip.segments();
        let embedded = |high: u16, low: u16| {
            let [a, b] = high.to_be_bytes();
            let [c, d] = low.to_be_bytes();
            v4(Ipv4Addr::new(a, b, c, d))
        };
        ip.is_loopback()
            || ip.is_unspecified()
            || ip.is_multicast()
            || (s[0] & 0xffc0) == 0xfe80
            || (s[0] & 0xffc0) == 0xfec0
            || (s[0] & 0xfe00) == 0xfc00
            // Forms that carry an IPv4 address: mapped, compatible, NAT64 and 6to4.
            || ((s[..5] == [0; 5] && (s[5] == 0xffff || s[5] == 0)) && embedded(s[6], s[7]))
            || (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] && embedded(s[6], s[7]))
            || (s[..3] == [0x64, 0xff9b, 1])
            || (s[0] == 0x2002 && embedded(s[1], s[2]))
    }
    match ip {
        IpAddr::V4(ip) => v4(ip),
        IpAddr::V6(ip) => v6(ip),
    }
}

/// One lookup, and the connection goes to an address that was checked, so a name cannot change in between.
fn dial(host: &str, port: u16) -> Result<TcpStream, Refusal> {
    let found: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|_| Refusal::BadGateway)?
        .collect();
    // Asking for `localhost` or an address by number is asking for exactly that.
    let named = host != "localhost" && host.parse::<Ipv4Addr>().is_err();
    let mut usable: Vec<SocketAddr> = found
        .into_iter()
        .filter(|a| !named || !is_local(a.ip()))
        .collect();
    if usable.is_empty() {
        return Err(Refusal::Forbidden);
    }
    // Some networks offer IPv6 and then drop it.
    usable.sort_by_key(SocketAddr::is_ipv6);
    connect_any(&usable, CONNECT_TIME).ok_or(Refusal::BadGateway)
}

/// Each address gets an equal share of the time left, so a silent one cannot use it all.
fn connect_any(addresses: &[SocketAddr], within: Duration) -> Option<TcpStream> {
    let deadline = Instant::now() + within;
    (1..=addresses.len())
        .rev()
        .zip(addresses)
        .find_map(|(waiting, address)| {
            let left = deadline.saturating_duration_since(Instant::now());
            let share = left / u32::try_from(waiting).ok()?;
            // A zero timeout is an error, not a panic.
            TcpStream::connect_timeout(address, share).ok()
        })
}

fn serve(shared: &Shared, id: u64, mut client: TcpStream) {
    if !shared.track(id, &client) {
        return;
    }
    let Some((head, rest)) = read_head(&mut client) else {
        return refuse(client, Refusal::BadRequest);
    };
    let Some(request) = parse(&head) else {
        return refuse(client, Refusal::BadRequest);
    };
    // Asked before any lookup, so a refused name leaves no trace outside.
    let allowed = || (shared.allowed)(&request.host, request.port);
    if !allowed() {
        return refuse(client, Refusal::Forbidden);
    }
    let server = match dial(&request.host, request.port) {
        Ok(server) => server,
        Err(why) => return refuse(client, why),
    };
    // Looking up and connecting take time, in which the contract may be revoked.
    if !shared.track(id, &server) || !allowed() {
        return refuse(client, Refusal::Forbidden);
    }
    let _ = client.set_read_timeout(None);
    let _ = relay(client, server, &request, rest, &|| {
        allowed() && !shared.stop.load(Ordering::SeqCst)
    });
}

/// Copies both ways until both ends finish, or `allowed` turns false.
fn relay(
    mut client: TcpStream,
    mut server: TcpStream,
    request: &Request,
    rest: Vec<u8>,
    allowed: &dyn Fn() -> bool,
) -> io::Result<()> {
    let upload = match &request.forward {
        None => {
            client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
            u64::MAX
        }
        Some((head, body)) => {
            server.write_all(head)?;
            *body
        }
    };
    let tunnel = request.forward.is_none();
    let (done, finished) = mpsc::channel();
    let mut from = client.try_clone()?;
    let mut to = server.try_clone()?;
    let up_done = done.clone();
    thread::Builder::new().spawn(move || {
        // Only the announced body: anything after it would be a second, unchecked request.
        let mut body = io::Cursor::new(rest).chain(&mut from).take(upload);
        let ok = io::copy(&mut body, &mut to).is_ok();
        if tunnel {
            let _ = to.shutdown(Shutdown::Write);
        }
        let _ = up_done.send((false, ok));
    })?;
    let mut from = server.try_clone()?;
    let mut to = client.try_clone()?;
    thread::Builder::new().spawn(move || {
        let ok = io::copy(&mut from, &mut to).is_ok();
        let _ = to.shutdown(Shutdown::Write);
        let _ = done.send((true, ok));
    })?;
    let mut ways = 2;
    let mut checked = Instant::now();
    while ways > 0 {
        match finished.recv_timeout(RECHECK) {
            Ok((down, ok)) => {
                ways -= 1;
                // A plain request is over once the answer is; a failed copy ends a tunnel.
                if !ok || (down && !tunnel) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if checked.elapsed() >= RECHECK {
            if !allowed() {
                break;
            }
            checked = Instant::now();
        }
    }
    if !tunnel {
        finish(&mut client);
    }
    let _ = client.shutdown(Shutdown::Both);
    let _ = server.shutdown(Shutdown::Both);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_address_leaves_time_for_the_next() {
        let open = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        // Reserved for documentation: nothing answers there.
        let silent = "192.0.2.1:9".parse().unwrap();
        let addresses = [silent, open.local_addr().unwrap()];
        let stream = connect_any(&addresses, Duration::from_secs(1)).unwrap();
        assert_eq!(stream.peer_addr().unwrap(), addresses[1]);
    }

    #[test]
    fn local_addresses() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.100.100.100",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
        ] {
            assert!(is_local(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "93.184.215.14", "2606:4700::1", "::ffff:1.1.1.1"] {
            assert!(!is_local(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn strict_parsing() {
        for bad in [
            "GET / HTTP/1.1",
            "CONNECT example.com HTTP/1.1",
            "CONNECT [::1]:443 HTTP/1.1",
            "CONNECT a@example.com:443 HTTP/1.1",
            "CONNECT example.com:0 HTTP/1.1",
            "CONNECT example.com:+1 HTTP/1.1",
            "CONNECT example.com:65536 HTTP/1.1",
            "CONNECT example..com:443 HTTP/1.1",
            "GET https://example.com/ HTTP/1.1",
            "GET http://user:pw@example.com/ HTTP/1.1",
            "GET http://example.com\\@evil.test/ HTTP/1.1",
            "GET http://example.com/ HTTP/2",
            "GET  http://example.com/ HTTP/1.1",
            "POST http://example.com/ HTTP/1.1\r\nTransfer-Encoding: chunked",
            "POST http://example.com/ HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2",
            "GET http://example.com/ HTTP/1.1\r\nHost : x",
            "GET http://example.com/ HTTP/1.1\r\n folded: x",
            "GET http://example.com/ HTTP/1.1\r\nA: x\nB: y",
        ] {
            assert!(
                parse(format!("{bad}\r\n\r\n").as_bytes()).is_none(),
                "{bad}"
            );
        }
        let r = parse(
            b"GET http://Example.COM.:8080?q=1 HTTP/1.1\r\nHost: evil.test\r\n\
              Proxy-Authorization: x\r\nConnection: keep-alive\r\nAccept: */*\r\n\r\n",
        )
        .unwrap();
        assert_eq!((r.host.as_str(), r.port), ("example.com", 8080));
        assert_eq!(
            String::from_utf8(r.forward.unwrap().0).unwrap(),
            "GET /?q=1 HTTP/1.1\r\nHost: example.com:8080\r\nAccept: */*\r\nConnection: close\r\n\r\n"
        );
    }
}
