//! Run explicitly with cargo test --test webview_privacy -- --ignored.
//! Uses only a temporary profile and a local test origin.
#![cfg(windows)]

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::BOOL,
    Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
        },
    },
};

struct Fixture(Child);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// Only close this test's own floe window.
unsafe extern "system" fn close(hwnd: HWND, pid: LPARAM) -> BOOL {
    let mut owner = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut owner));
    if owner == pid.0 as u32 {
        let mut title = [0; 128];
        let len = GetWindowTextW(hwnd, &mut title);
        if String::from_utf16_lossy(&title[..len as usize]).contains("floe") {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, Default::default(), Default::default());
        }
    }
    true.into()
}

#[test]
#[ignore = "opens a temporary desktop WebView2 window"]
fn callback_parameters_do_not_reappear_in_headers_logs_or_floe_state() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    // The second loopback address is local to the test machine but outside
    // floe's exact development allowlist. No remote service is involved.
    let blocked = TcpListener::bind("127.0.0.2:0").unwrap();
    blocked.set_nonblocking(true).unwrap();
    let fixture = format!(
        r#"<!doctype html><title>fixture</title>
        <link rel="icon" href="/favicon.ico"><img src="/early">
        <img src="http://{}/cleartext" onerror="fetch('/blocked')">
        <script>setTimeout(()=>fetch('/later'),100)</script>"#,
        blocked.local_addr().unwrap()
    );
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let data = root.join("floe");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("preferences.json"), br#"{"onboarded":true}"#).unwrap();
    let log = root.join("diagnostics.txt");
    let output = fs::File::create(&log).unwrap();
    let url = format!(
        "http://{}/fixture?code=synthetic-marker",
        server.local_addr().unwrap()
    );
    let mut child = Fixture(
        Command::new(env!("CARGO_BIN_EXE_floe"))
            .env("FLOE_DIAGNOSTICS", "1")
            .env("LOCALAPPDATA", root)
            .env("APPDATA", root)
            .env("WEBVIEW2_USER_DATA_FOLDER", root.join("WebView2"))
            .env("FLOE_DOWNLOADS", root.join("Downloads"))
            .env_remove("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
            .arg(url)
            .stdout(Stdio::from(output.try_clone().unwrap()))
            .stderr(Stdio::from(output))
            .spawn()
            .unwrap(),
    );

    let deadline = Instant::now() + Duration::from_secs(25);
    let mut paths = std::collections::HashSet::new();
    while Instant::now() < deadline && paths.len() < 5 {
        assert!(child.0.try_wait().unwrap().is_none(), "floe exited early");
        let (mut stream, _) = match server.accept() {
            Ok(pair) => pair,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(25));
                continue;
            }
            Err(e) => panic!("{e}"),
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
        let Some(line) = lines.next() else { continue };
        let path = line.split_whitespace().nth(1).unwrap();
        for header in lines.take_while(|line| !line.is_empty()) {
            let h = header.to_ascii_lowercase();
            assert!(!h.contains("synthetic-marker"));
            if h.starts_with("referer:") {
                assert_eq!(
                    h,
                    format!("referer: http://{}/", server.local_addr().unwrap())
                );
            }
            assert!(!["authorization:", "cookie:"]
                .iter()
                .any(|k| h.starts_with(k)));
        }
        let body = match path {
            "/fixture?code=synthetic-marker" => fixture.as_str(),
            "/favicon.ico" | "/early" | "/later" | "/blocked" => "",
            _ => continue,
        };
        paths.insert(path.to_owned());
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    }
    assert_eq!(paths.len(), 5);
    assert_eq!(
        blocked.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let end = Instant::now() + Duration::from_secs(6);
    while child.0.try_wait().unwrap().is_none() && Instant::now() < end {
        unsafe { EnumWindows(Some(close), LPARAM(child.0.id() as isize)).unwrap() };
        thread::sleep(Duration::from_millis(300));
    }
    assert!(child.0.try_wait().unwrap().is_some_and(|s| s.success()));
    let marker = fs::read(data.join("profile.key-id")).unwrap();
    let account = uuid::Uuid::from_slice(&marker[..16]).unwrap();
    keyring::Entry::new("org.floe.browser.local-profile.v1", &account.to_string())
        .unwrap()
        .delete_credential()
        .unwrap();
    let diagnostics = fs::read_to_string(log).unwrap();
    assert!(diagnostics.contains("chrome ready") && diagnostics.contains("page load finished"));
    assert!(!diagnostics.contains("synthetic-marker"));
    assert!(data.join("session.json").is_file());
    for file in fs::read_dir(data).unwrap().flatten() {
        if file.path().extension().is_some_and(|s| s == "json") {
            let data = fs::read(file.path()).unwrap();
            assert!(data.starts_with(b"FLOE\0\x01"));
            assert!(!String::from_utf8_lossy(&data).contains("synthetic-marker"));
        }
    }
}
