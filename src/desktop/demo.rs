//! The page that the tour shows in Safari's sign-in window on a Mac. The window is
//! the real one (`macos_sheet.rs`), so that nobody meets it for the first time at
//! their bank. The page says that it is a demo and asks for nothing.
//!
//! It comes from this computer: a listener on the loopback address, at a path that
//! nobody can guess, for as long as the window is open.
use std::{
    io::{Read, Result, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use url::Url;

const PAGE: &str = include_str!("demo.html");
/// A browser that opens a connection and says nothing does not hold up the next.
const PATIENCE: Duration = Duration::from_secs(1);

pub struct Door {
    at: SocketAddr,
    shut: Arc<AtomicBool>,
}

impl Drop for Door {
    fn drop(&mut self) {
        self.shut.store(true, Ordering::Release);
        // It is waiting for somebody to knock.
        let _ = TcpStream::connect_timeout(&self.at, PATIENCE);
    }
}

pub fn open() -> Result<(Url, Door)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let at = listener.local_addr()?;
    let path = format!("/{}", uuid::Uuid::new_v4().simple());
    let url = Url::parse(&format!("http://{at}{path}")).map_err(std::io::Error::other)?;
    let shut = Arc::new(AtomicBool::new(false));
    let door = Door {
        at,
        shut: shut.clone(),
    };
    std::thread::Builder::new()
        .name("sign-in demo".into())
        .spawn(move || {
            for visitor in listener.incoming() {
                if shut.load(Ordering::Acquire) {
                    return;
                }
                let _ = visitor.and_then(|stream| answer(stream, &path));
            }
        })?;
    Ok((url, door))
}

fn answer(mut stream: TcpStream, path: &str) -> Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    // Only the first line matters, and the whole request of a browser fits.
    let mut asked = [0; 4096];
    let mut len = 0;
    let since = Instant::now();
    while len < asked.len() && !asked[..len].windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut asked[len..])? {
            0 => break,
            more => len += more,
        }
        if since.elapsed() > PATIENCE {
            return Ok(());
        }
    }
    let known = asked[..len].starts_with(format!("GET {path} HTTP/1.1\r\n").as_bytes());
    let (status, body) = if known {
        ("200 OK", PAGE)
    } else {
        ("404 Not Found", "")
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn only_the_demo_page_is_served_and_only_while_the_window_is_open() {
    let ask = |at: SocketAddr, line: &str| {
        let mut stream = TcpStream::connect(at).ok()?;
        write!(stream, "{line} HTTP/1.1\r\nHost: {at}\r\n\r\n").ok()?;
        let mut all = String::new();
        stream.read_to_string(&mut all).ok()?;
        Some(all)
    };
    let (url, door) = open().unwrap();
    let at = door.at;
    assert!(at.ip().is_loopback());
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    let page = ask(at, &format!("GET {}", url.path())).unwrap();
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n") && page.ends_with(PAGE));
    assert!(page.contains("default-src 'none'"));
    // It says what it is, asks for nothing, and its one link ends the session.
    assert!(PAGE.contains("This is a demo") && PAGE.contains("href=\"floe://"));
    assert!(!PAGE.contains("<input") && !PAGE.contains("<script") && !PAGE.contains("<form"));
    for line in ["GET /", "GET /favicon.ico", "POST /"] {
        assert!(ask(at, line).unwrap().starts_with("HTTP/1.1 404"), "{line}");
    }
    let (other, _) = open().unwrap();
    assert_ne!(url.path(), other.path());
    drop(door);
    std::thread::sleep(Duration::from_millis(50));
    assert!(ask(at, "GET /").is_none_or(|all| all.is_empty()));
}
