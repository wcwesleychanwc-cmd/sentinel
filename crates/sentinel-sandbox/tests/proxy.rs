//! The egress proxy over real loopback sockets. Nothing here needs the internet or a DNS server.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sentinel_sandbox::EgressProxy;

const WAIT: Duration = Duration::from_secs(5);

/// Records what each connection sends until it closes its side or goes quiet, answers `reply`, and closes.
fn server(reply: &'static str) -> (u16, Receiver<String>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            s.set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            let mut got = Vec::new();
            let _ = s.read_to_end(&mut got);
            let _ = s.write_all(reply.as_bytes());
            let _ = tx.send(String::from_utf8_lossy(&got).into_owned());
        }
    });
    (port, rx)
}

fn connect(proxy: u16) -> TcpStream {
    let s = TcpStream::connect((Ipv4Addr::LOCALHOST, proxy)).unwrap();
    s.set_read_timeout(Some(WAIT)).unwrap();
    s
}

/// Sends `request` and returns everything that comes back.
fn exchange(proxy: u16, request: &str) -> String {
    let mut s = connect(proxy);
    s.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out
}

/// A CONNECT tunnel that the proxy has confirmed.
fn tunnel(proxy: u16, target: &str) -> TcpStream {
    let mut s = connect(proxy);
    write!(s, "CONNECT {target} HTTP/1.1\r\n\r\n").unwrap();
    let mut answer = [0; 39];
    s.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"HTTP/1.1 200 Connection Established\r\n\r\n");
    s
}

fn echo_server() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut s.try_clone().unwrap(), &mut &s);
            });
        }
    });
    port
}

#[track_caller]
fn assert_closed(s: &mut TcpStream) {
    match s.read(&mut [0; 16]) {
        Ok(0) => {}
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
        other => panic!("still open: {other:?}"),
    }
}

#[test]
fn a_plain_request_is_rewritten_and_forwards_only_its_own_body() {
    let (port, got) = server("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nhi");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    let proxy = EgressProxy::start(move |host, port| {
        log.lock().unwrap().push(format!("{host}:{port}"));
        host == "localhost"
    })
    .unwrap();
    // A second request rides behind the body, aimed at a host that was never asked about.
    let out = exchange(
        proxy.port(),
        &format!(
            "POST http://LOCALHOST.:{port}/p?q HTTP/1.1\r\nHost: evil.test\r\nContent-Length: 4\r\n\
             Proxy-Authorization: x\r\n\r\nbodyGET /second HTTP/1.1\r\nHost: evil.test\r\n\r\n"
        ),
    );
    assert!(out.ends_with("\r\n\r\nhi"), "{out}");
    assert_eq!(
        got.recv_timeout(WAIT).unwrap(),
        format!(
            "POST /p?q HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbody"
        )
    );
    // Asked before the lookup and again after connecting, never about another target.
    let asked = asked.lock().unwrap();
    assert!(
        asked.len() == 2 && asked.iter().all(|a| *a == format!("localhost:{port}")),
        "{asked:?}"
    );
}

#[test]
fn a_refusal_connects_nowhere_and_names_nothing() {
    let (port, got) = server("never");
    let proxy = EgressProxy::start(|_, _| false).unwrap();
    for request in [
        format!("CONNECT localhost:{port} HTTP/1.1\r\n\r\n"),
        format!("GET http://localhost:{port}/synthetic-secret HTTP/1.1\r\n\r\n"),
    ] {
        let out = exchange(proxy.port(), &request);
        assert!(out.starts_with("HTTP/1.1 403 "), "{out}");
        assert!(
            !out.contains("localhost") && !out.contains("synthetic"),
            "{out}"
        );
    }
    assert!(got.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn a_name_may_not_lead_back_to_this_machine() {
    let (port, got) = server("HTTP/1.1 200 OK\r\n\r\n");
    let proxy = EgressProxy::start(|_, _| true).unwrap();
    // `127.1` is not an address as written, so it is a name, and it resolves to loopback.
    for host in ["127.1", "2130706433", "0x7f.0.0.1"] {
        let out = exchange(
            proxy.port(),
            &format!("CONNECT {host}:{port} HTTP/1.1\r\n\r\n"),
        );
        assert!(!out.starts_with("HTTP/1.1 200"), "{host}: {out}");
    }
    assert!(got.recv_timeout(Duration::from_millis(300)).is_err());
    // Asked for by number, it is what the contract allowed.
    drop(tunnel(proxy.port(), &format!("127.0.0.1:{port}")));
    assert!(got.recv_timeout(WAIT).is_ok());
}

#[test]
fn bad_requests_are_refused_before_anything_is_asked() {
    let proxy = EgressProxy::start(|_, _| panic!("asked")).unwrap();
    let huge = format!("GET http://a.test/ HTTP/1.1\r\nX: {}", "a".repeat(20_000));
    for request in [
        "GET / HTTP/1.1\r\n\r\n",
        "CONNECT [::1]:443 HTTP/1.1\r\n\r\n",
        "CONNECT a@b.test:443 HTTP/1.1\r\n\r\n",
        huge.as_str(),
    ] {
        let mut s = connect(proxy.port());
        let _ = s.write_all(request.as_bytes());
        let _ = s.shutdown(Shutdown::Write);
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        // A reset can lose the answer to the oversized head; it must never be a success.
        assert!(out.is_empty() || out.starts_with("HTTP/1.1 400 "), "{out}");
    }
}

#[test]
fn revoking_closes_an_open_tunnel() {
    let port = echo_server();
    let allowed = Arc::new(AtomicBool::new(true));
    let now = Arc::clone(&allowed);
    let proxy = EgressProxy::start(move |_, _| now.load(Ordering::SeqCst)).unwrap();
    let mut s = tunnel(proxy.port(), &format!("localhost:{port}"));
    let mut back = [0; 4];
    s.write_all(b"ping").unwrap();
    s.read_exact(&mut back).unwrap();
    assert_eq!(&back, b"ping");
    let revoked = Instant::now();
    allowed.store(false, Ordering::SeqCst);
    assert_closed(&mut s);
    assert!(revoked.elapsed() < Duration::from_millis(2500));
}

#[test]
fn dropping_the_proxy_closes_the_listener_and_the_tunnels() {
    let port = echo_server();
    let proxy = EgressProxy::start(|_, _| true).unwrap();
    let own = proxy.port();
    let mut open = tunnel(own, &format!("localhost:{port}"));
    let mut idle = connect(own);
    drop(proxy);
    assert_closed(&mut open);
    assert_closed(&mut idle);
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, own)).is_err());
}

#[test]
fn connections_are_limited() {
    let proxy = EgressProxy::start(|_, _| true).unwrap();
    let held: Vec<TcpStream> = (0..128).map(|_| connect(proxy.port())).collect();
    let mut extra = connect(proxy.port());
    // Closed at once, long before the 10 seconds an idle request is given.
    assert_closed(&mut extra);
    drop(held);
}
